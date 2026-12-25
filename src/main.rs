#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use anyhow::Result;
use clap::{Parser, Subcommand};
use neeg4speed::{dashboard, discovery::VALID_SLEEP_STAGES, pipeline};
use std::path::PathBuf;

/// neeg4speed: EEG cleaning, sleep staging, HEP and features. EDF / BrainVision / text in; Parquet, CSV, figures and a dashboard out.
/// (HEP_parquet_generation.py + edf_cleaning.py + 6_hep_group_comparison.py).
#[derive(Parser)]
#[command(name = "neeg4speed", version)]
struct Cli {
    /// Cap the worker threads used for the parallel DSP (default: all cores). Useful on shared servers.
    #[arg(long, global = true)]
    threads: Option<usize>,
    /// Sampling rate (Hz) of text inputs (.csv/.tsv/.txt) that have neither a time column nor a
    /// `# sfreq = ...` line.
    #[arg(long, global = true)]
    sfreq: Option<f64>,
    /// Unit of text inputs without a `# unit = ...` line: V, mV, uV or nV.
    #[arg(long, global = true, default_value = "uV")]
    unit: String,
    /// Use the reference pipeline's exact channel-name rules (bit-identical results with the Python
    /// reference). Default: also recognise all 10-05 labels (T7, FC1, POz, ...) as EEG and ECG*/EKG*
    /// names as ECG.
    #[arg(long, global = true)]
    reference_channels: bool,
    /// Process every channel over the whole recording, exactly as the Python reference does
    /// (bit-identical outputs, slower). Default: the EEG channels not used for sleep staging are
    /// processed only around the selected segment (same results to ~1e-7).
    #[arg(long, global = true)]
    exact: bool,
    /// Also write a .csv next to every Parquet table.
    #[arg(long, global = true)]
    csv: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

/// HEP options shared by `run` and `features`.
#[derive(clap::Args, Clone)]
struct HepArgs {
    /// Also compute the ICA variant of the HEP (picard ICA, ECG components removed;
    /// `_process_patient_worker(apply_ica=True)`), written to hep_ica/ and features/ica/.
    #[arg(long)]
    ica: bool,
    /// Disable the patient-specific cardiac field artifact removal (ps-CFAR) that is applied to
    /// the EEG before HEP averaging by default. Without it hep/ holds only the uncleaned,
    /// Python-identical HEP; with it the uncleaned HEP is kept as kind `hep_raw`.
    #[arg(long)]
    no_cfar: bool,
    /// HEP feature windows in ms after the R-peak (comma list, a-b or a:b).
    #[arg(long, default_value = "200-400,250-400,100-250")]
    hep_windows: String,
    /// Baseline (ms, a:b, e.g. -200:-50) subtracted from each HEP channel before measuring
    /// features (default: none, like the Python averages).
    #[arg(long, allow_hyphen_values = true)]
    hep_baseline: Option<String>,
    /// Width (ms) of the post-R HEP mean-amplitude bins (0 = off).
    #[arg(long, default_value_t = 50.0)]
    hep_bin_ms: f64,
    /// Patients processed concurrently (each patient's DSP is already multi-threaded).
    #[arg(short, long, default_value_t = 1)]
    jobs: usize,
    /// Do not regenerate dashboard.html after every patient.
    #[arg(long)]
    no_dashboard: bool,
    /// Do not write the per-patient SVG figures.
    #[arg(long)]
    no_figures: bool,
    /// Only print errors and the final summary (no per-step console messages).
    #[arg(short, long)]
    quiet: bool,
    /// PSWE: power-frequency threshold (Hz) below which a window is slow.
    #[arg(long, default_value_t = 6.0)]
    pswe_threshold: f64,
    /// PSWE: minimum event duration (s).
    #[arg(long, default_value_t = 5.0)]
    pswe_min_duration: f64,
    /// PSWE: sliding window length and step (s), as WINDOW:STEP.
    #[arg(long, default_value = "2:1")]
    pswe_window: String,
    /// PSWE: power frequency per window: median (default) or mean (legacy MPF definition).
    #[arg(long, default_value = "median")]
    pswe_frequency: String,
    /// PSWE: channels that must be in an event at once for a global event (0 = max(2, 25 %)).
    #[arg(long, default_value_t = 0)]
    pswe_min_channels: usize,
}

impl HepArgs {
    fn pswe_opts(&self) -> Result<neeg4speed::features::pswe::PsweOptions> {
        use neeg4speed::features::pswe::{Mpf, PsweOptions};
        let (w, st) = self.pswe_window.split_once(':').ok_or_else(|| anyhow::anyhow!("--pswe-window must be WINDOW:STEP"))?;
        Ok(PsweOptions {
            window_s: w.trim().parse()?,
            step_s: st.trim().parse()?,
            threshold_hz: self.pswe_threshold,
            min_duration_s: self.pswe_min_duration,
            mpf: match self.pswe_frequency.as_str() {
                "median" => Mpf::Median,
                "mean" => Mpf::Mean,
                o => anyhow::bail!("--pswe-frequency must be median or mean, got {o}"),
            },
            min_channels: self.pswe_min_channels,
            ..Default::default()
        })
    }
    fn hep_opts(&self) -> Result<neeg4speed::features::hep_features::HepFeatureOptions> {
        use neeg4speed::features::hep_features as hf;
        Ok(hf::HepFeatureOptions {
            windows: hf::parse_windows(&self.hep_windows)?,
            baseline: match &self.hep_baseline {
                Some(b) => {
                    let (a, c) = hf::parse_range(b)?;
                    Some((a / 1000.0, c / 1000.0))
                }
                None => None,
            },
            bin_width: self.hep_bin_ms / 1000.0,
        })
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Process EDF files / directories: staging, cleaning, HEP -> Parquet + dashboard.
    Run {
        /// EDF files or directories (searched recursively). Project name = folder after EDF_Format.
        #[arg(required = true)]
        edf: Vec<PathBuf>,
        /// Output directory.
        #[arg(short, long, default_value = "neeg4speed_output")]
        out: PathBuf,
        /// Sleep stage(s) to extract: N3, R, W, light_sleep (repeat or comma-separate).
        #[arg(long, default_value = "light_sleep", value_delimiter = ',')]
        stage: Vec<String>,
        #[arg(short = 's', long, default_value_t = 5)]
        step_sec: i64,
        #[arg(long, default_value_t = 10)]
        n1_duration_min: u32,
        /// Re-process patients that previously failed for sleep-stage reasons.
        #[arg(long)]
        rerun_failed: bool,
        /// Process patients in reverse order (Z->A).
        #[arg(long)]
        reverse: bool,
        /// Text file with patient IDs (one per line) to restrict processing to.
        #[arg(long)]
        patient_ids_file: Option<PathBuf>,
        /// CSV with a patient_id column of patients to exclude (default: <out>/segments/excluded_patients.csv).
        #[arg(long)]
        excluded_csv: Option<PathBuf>,
        /// Rename *.edf files to upper case on disk like the Python script (off by default:
        /// patient IDs are computed from the upper-cased names either way).
        #[arg(long)]
        rename_upper: bool,
        /// Stop after cleaning (no HEP).
        #[arg(long)]
        skip_hep: bool,
        /// Do not write the research feature tables (features/ and research_table).
        #[arg(long)]
        skip_features: bool,
        /// List what would be done for each patient (process / skip / HEP only) and exit.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        hep: HepArgs,
    },
    /// Recompute HEP (with CFAR unless --no-cfar) and every feature table from the saved cleaned
    /// segments of an output directory, without re-reading, re-staging or re-cleaning EDFs (use it
    /// after changing feature options or upgrading). Updates research tables and the dashboard.
    Features {
        #[arg(short, long, default_value = "neeg4speed_output")]
        out: PathBuf,
        /// Only these projects (default: all under <out>/results).
        #[arg(long, value_delimiter = ',')]
        project: Vec<String>,
        /// Only these stages (default: all).
        #[arg(long, value_delimiter = ',')]
        stage: Vec<String>,
        /// Text file with patient IDs (one per line) to restrict to.
        #[arg(long)]
        patient_ids_file: Option<PathBuf>,
        #[command(flatten)]
        hep: HepArgs,
    },
    /// Merge the research tables of every run into <out>/cohort/research_table_{long,wide}.{parquet,csv}.
    Cohort {
        #[arg(short, long, default_value = "neeg4speed_output")]
        out: PathBuf,
        #[arg(long, value_delimiter = ',')]
        project: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        stage: Vec<String>,
    },
    /// Quick overview of EDF files: duration, sampling rate, channel roles (EEG/ECG/EOG/EMG after
    /// rename_channels), annotations, date. Flags files without ECG.
    Inspect {
        #[arg(required = true)]
        edf: Vec<PathBuf>,
        /// Also read the signals and detect the line frequency (slower).
        #[arg(long)]
        line_freq: bool,
        /// Print JSON instead of a table.
        #[arg(long)]
        json: bool,
    },
    /// Whole-recording cleaning + feature extraction (port of edf_cleaning.py): every EDF is cut
    /// into 60-minute chunks, cleaned with clean_mne_raw and summarised by eeg_data_to_features.
    Recordings {
        /// EDF files or directories (searched recursively).
        #[arg(required = true)]
        edf: Vec<PathBuf>,
        #[arg(short, long, default_value = "neeg4speed_output")]
        out: PathBuf,
        /// Project name (default: derived from the first input like the stage pipeline).
        #[arg(long)]
        project: Option<String>,
        /// eeg_data_to_features window size (s).
        #[arg(long, default_value_t = 5.0)]
        window_size_sec: f64,
        /// eeg_data_to_features minimum duration (s).
        #[arg(long, default_value_t = 5.0)]
        min_duration_sec: f64,
        /// Do not write the cleaned EEG parquet per chunk.
        #[arg(long)]
        no_cleaned: bool,
        /// Do not write the per-window MPF / PSWE / PSD tables.
        #[arg(long)]
        no_windows: bool,
        /// Files processed in parallel.
        #[arg(short, long, default_value_t = 1)]
        jobs: usize,
        #[arg(short, long)]
        quiet: bool,
    },
    /// Convert a recording between formats: EDF/BDF/BrainVision/text in; .csv, .vhdr (BrainVision,
    /// float32) or .parquet (one column per channel, volts) out.
    Convert {
        input: PathBuf,
        output: PathBuf,
    },
    /// (Re)generate every SVG figure (figures/) and manifest.json of an output directory.
    Figures {
        #[arg(short, long, default_value = "neeg4speed_output")]
        out: PathBuf,
    },
    /// (Re)generate <out>/dashboard.html from existing results.
    Dashboard {
        #[arg(short, long, default_value = "neeg4speed_output")]
        out: PathBuf,
        /// Add an auto-refresh meta tag (seconds).
        #[arg(long)]
        refresh: Option<u32>,
    },
    /// Compare groups: join the feature table with clinical data and run the statistics
    /// (descriptives, normality, parametric + rank tests, effect sizes with CIs, ANCOVA, paired
    /// designs, post hoc, correlations, FDR). Writes tables, report.md (Methods/Results text,
    /// Table 1) and report.html with figures.
    Stats {
        /// Clinical table (.csv / .tsv / .parquet): one row per subject (or recording), with an id
        /// column matching the feature table's patient_id and a group column.
        #[arg(short, long)]
        clinical: PathBuf,
        /// Group column of the clinical table (e.g. diagnosis).
        #[arg(short, long)]
        group: String,
        /// Feature source: a neeg4speed output directory (its cohort table is built if needed) or a
        /// feature table file (.csv / .parquet).
        #[arg(short, long, default_value = "neeg4speed_output")]
        features: PathBuf,
        /// Output directory (default: <features dir>/stats/<group>).
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Subject id column of the clinical table (default: auto-detect patient_id / subject_id / id ...).
        #[arg(long)]
        id_column: Option<String>,
        /// Subject id column of the feature table (default: patient_id).
        #[arg(long)]
        feature_id_column: Option<String>,
        /// Groups to compare, in this order (comma-separated; default: every level).
        #[arg(long, value_delimiter = ',')]
        groups: Vec<String>,
        /// Reference group (effects are other minus reference; default: a level named control/HC/pre, else the first).
        #[arg(long)]
        control: Option<String>,
        /// Covariates for the adjusted model, e.g. age,sex (numeric as is, text dummy-coded).
        #[arg(long, value_delimiter = ',')]
        covariates: Vec<String>,
        /// Clinical scores to correlate with every feature (Spearman), e.g. moca,seizure_freq.
        #[arg(long, value_delimiter = ',')]
        correlate: Vec<String>,
        /// Clinical columns for Table 1 (default: every column except id / group / pair-by).
        #[arg(long, value_delimiter = ',')]
        table1: Vec<String>,
        /// Paired design: column identifying the subject; the group column then holds the two
        /// conditions (e.g. pre / post).
        #[arg(long)]
        pair_by: Option<String>,
        /// Only these sleep stages of the feature table (default: each stage analysed separately).
        #[arg(long, value_delimiter = ',')]
        stage: Vec<String>,
        /// Only features whose name matches this regex (e.g. '^(pswe|hep|hrv)_').
        #[arg(long)]
        include: Option<String>,
        /// Drop features whose name matches this regex.
        #[arg(long)]
        exclude: Option<String>,
        /// Also test per-channel features (columns naming a 10-20 electrode); default: regional
        /// and global features only, to keep the multiple-comparison burden reasonable.
        #[arg(long)]
        per_channel: bool,
        /// FDR level.
        #[arg(long, default_value_t = 0.05)]
        alpha: f64,
        /// Test family: auto (Shapiro-Wilk decides), parametric or nonparametric.
        #[arg(long, default_value = "auto")]
        test: String,
        /// Minimum non-missing values per group for a feature to be tested.
        #[arg(long, default_value_t = 3)]
        min_n: usize,
        /// Features shown in the figures and the report tables.
        #[arg(long, default_value_t = 12)]
        top: usize,
    },
}

fn read_ids(p: &Option<PathBuf>) -> Result<Option<Vec<String>>> {
    Ok(match p {
        Some(p) => Some(std::fs::read_to_string(p)?.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()),
        None => None,
    })
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    neeg4speed::formats::set_text_defaults(cli.sfreq, &cli.unit);
    neeg4speed::output::set_csv_mirror(cli.csv);
    neeg4speed::channels::set_extended_channel_names(!cli.reference_channels);
    neeg4speed::pipeline::set_exact(cli.exact);
    // NEEG4SPEED_STAGE_TIMES=1: print per-stage seconds as one JSON line on stderr at exit (benchmark aid)
    struct StageDump;
    impl Drop for StageDump {
        fn drop(&mut self) {
            if std::env::var_os("NEEG4SPEED_STAGE_TIMES").is_some() {
                eprintln!("{}", neeg4speed::logging::stage_times_json());
            }
        }
    }
    let _stage_dump = StageDump;
    if let Some(n) = cli.threads {
        rayon::ThreadPoolBuilder::new().num_threads(n.max(1)).build_global()?;
    }
    match cli.cmd {
        Cmd::Run {
            edf,
            out,
            stage,
            step_sec,
            n1_duration_min,
            rerun_failed,
            reverse,
            patient_ids_file,
            excluded_csv,
            rename_upper,
            skip_hep,
            skip_features,
            dry_run,
            hep,
        } => {
            for s in &stage {
                anyhow::ensure!(VALID_SLEEP_STAGES.contains(&s.as_str()), "invalid stage {s:?}; choose from {VALID_SLEEP_STAGES:?}");
            }
            neeg4speed::logging::set_quiet(hep.quiet);
            let patient_ids = read_ids(&patient_ids_file)?;
            let hep_opts = hep.hep_opts()?;
            std::fs::create_dir_all(&out)?;
            for s in stage {
                let cfg = pipeline::RunConfig {
                    edf_roots: edf.clone(),
                    out: out.clone(),
                    stage: s,
                    step_sec,
                    n1_duration_min,
                    rerun_failed,
                    reverse,
                    patient_ids: patient_ids.clone(),
                    excluded_csv: excluded_csv.clone(),
                    jobs: hep.jobs.max(1),
                    rename_upper,
                    skip_hep,
                    features: !skip_features,
                    ica: hep.ica,
                    cfar: !hep.no_cfar,
                    hep_opts: hep_opts.clone(),
                    pswe: hep.pswe_opts()?,
                    dry_run,
                    refeature: false,
                    figures: !hep.no_figures,
                    quiet: hep.quiet,
                    dashboard: !hep.no_dashboard && !dry_run,
                };
                pipeline::run(&cfg)?;
            }
            if !dry_run {
                let p = dashboard::write(&out, None)?;
                println!("Dashboard: {}", p.display());
                println!("Manifest: {}", neeg4speed::tools::write_manifest(&out)?.display());
            }
        }
        Cmd::Features { out, project, stage, patient_ids_file, hep } => {
            neeg4speed::logging::set_quiet(hep.quiet);
            let patient_ids = read_ids(&patient_ids_file)?;
            let hep_opts = hep.hep_opts()?;
            let mut n = 0;
            let mut dirs: Vec<PathBuf> =
                std::fs::read_dir(out.join("results")).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
            dirs.sort();
            for d in dirs {
                let Ok(meta) = std::fs::read_to_string(d.join("run_meta.json")) else { continue };
                let meta: serde_json::Value = serde_json::from_str(&meta)?;
                let (Some(p), Some(s)) = (meta["project"].as_str(), meta["stage"].as_str()) else { continue };
                if (!project.is_empty() && !project.iter().any(|x| x == p)) || (!stage.is_empty() && !stage.iter().any(|x| x == s)) {
                    continue;
                }
                let roots: Vec<PathBuf> = meta["edf_roots"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(PathBuf::from)).collect()).unwrap_or_default();
                let roots = if roots.is_empty() { vec![PathBuf::from(format!("EDF_Format/{p}"))] } else { roots };
                println!("== {p} / {s}");
                let cfg = pipeline::RunConfig {
                    edf_roots: roots,
                    out: out.clone(),
                    stage: s.to_string(),
                    step_sec: meta["step_sec"].as_i64().unwrap_or(5),
                    n1_duration_min: meta["n1_duration_min"].as_u64().unwrap_or(10) as u32,
                    rerun_failed: false,
                    reverse: false,
                    patient_ids: patient_ids.clone(),
                    excluded_csv: None,
                    jobs: hep.jobs.max(1),
                    rename_upper: false,
                    skip_hep: false,
                    features: true,
                    ica: hep.ica,
                    cfar: !hep.no_cfar,
                    hep_opts: hep_opts.clone(),
                    pswe: hep.pswe_opts()?,
                    dry_run: false,
                    refeature: true,
                    figures: !hep.no_figures,
                    quiet: hep.quiet,
                    dashboard: !hep.no_dashboard,
                };
                pipeline::run_for_project(&cfg, p)?;
                n += 1;
            }
            anyhow::ensure!(n > 0, "no runs found under {}/results (with run_meta.json)", out.display());
            let p = dashboard::write(&out, None)?;
            println!("Dashboard: {}", p.display());
            println!("Manifest: {}", neeg4speed::tools::write_manifest(&out)?.display());
        }
        Cmd::Cohort { out, project, stage } => {
            for p in neeg4speed::tools::cohort(&out, &project, &stage)? {
                println!("wrote {}", p.display());
            }
            neeg4speed::tools::write_manifest(&out)?;
        }
        Cmd::Inspect { edf, line_freq, json } => neeg4speed::tools::inspect(&edf, line_freq, json)?,
        Cmd::Recordings { edf, out, project, window_size_sec, min_duration_sec, no_cleaned, no_windows, jobs, quiet } => {
            neeg4speed::logging::set_quiet(quiet);
            std::fs::create_dir_all(&out)?;
            neeg4speed::recordings::run(&neeg4speed::recordings::RecordingsConfig {
                inputs: edf,
                out: out.clone(),
                project,
                window_size_sec,
                min_duration_sec,
                write_cleaned: !no_cleaned,
                write_windows: !no_windows,
                jobs: jobs.max(1),
                quiet,
            })?;
            println!("Manifest: {}", neeg4speed::tools::write_manifest(&out)?.display());
        }
        Cmd::Convert { input, output } => {
            let raw = neeg4speed::formats::read_raw(&input)?;
            if let Some(d) = output.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(d)?;
            }
            match output.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
                Some("csv") => neeg4speed::formats::write_text(&raw, &output)?,
                Some("vhdr") => neeg4speed::formats::write_brainvision(&raw, &output)?,
                Some("parquet") => neeg4speed::output::write_segment(&output, &raw, &[])?,
                _ => anyhow::bail!("output must end in .csv, .vhdr or .parquet"),
            }
            println!("{}: {} channels x {} samples @ {} Hz -> {}", input.display(), raw.ch_names.len(), raw.n_times(), raw.sfreq, output.display());
        }
        Cmd::Figures { out } => {
            let n = neeg4speed::tools::regenerate_figures(&out)?;
            println!("wrote {n} figure(s) under {}", out.join("figures").display());
            println!("manifest: {}", neeg4speed::tools::write_manifest(&out)?.display());
        }
        Cmd::Stats {
            clinical, group, features, out, id_column, feature_id_column, groups, control, covariates, correlate, table1, pair_by,
            stage, include, exclude, per_channel, alpha, test, min_n, top,
        } => {
            use neeg4speed::stats::{StatsOptions, TestChoice};
            let out = out.unwrap_or_else(|| {
                let base = if features.is_dir() { features.clone() } else { features.parent().map(|p| p.to_path_buf()).unwrap_or_default() };
                base.join("stats").join(&group)
            });
            let opts = StatsOptions {
                features, clinical, id_column, feature_id_column, group, groups, control, covariates, correlate, table1, pair_by,
                stages: stage,
                include: include.map(|r| regex::Regex::new(&r)).transpose()?,
                exclude: exclude.map(|r| regex::Regex::new(&r)).transpose()?,
                per_channel, alpha,
                test: match test.as_str() {
                    "auto" => TestChoice::Auto,
                    "parametric" => TestChoice::Parametric,
                    "nonparametric" | "non-parametric" => TestChoice::Nonparametric,
                    o => anyhow::bail!("--test must be auto, parametric or nonparametric, got {o}"),
                },
                min_n: min_n.max(2), top, out: out.clone(),
            };
            let files = neeg4speed::stats::run(&opts)?;
            for f in files.iter().filter(|f| f.extension().map(|e| e == "html" || e == "md").unwrap_or(false)) {
                println!("{}", f.display());
            }
            println!("Statistics written to {}", out.display());
        }
        Cmd::Dashboard { out, refresh } => {
            let p = dashboard::write(&out, refresh)?;
            println!("Dashboard: {}", p.display());
        }
    }
    Ok(())
}
