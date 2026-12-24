"""Build the white paper from the benchmark results.

usage: python docs/whitepaper/build.py            (reads bench/results.json)
Writes docs/whitepaper/eeg4ai-whitepaper.md (numbers filled in), .html and .pdf (pandoc + headless Chromium).
"""
import json, math, subprocess, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(ROOT / "bench"))
from plot_benchmark import agreement, name, sub  # noqa: E402

CSS = """
@page { size: A4; margin: 18mm 17mm 20mm 17mm; }
body { font-family: "Charter", "Georgia", "DejaVu Serif", serif; font-size: 10.6pt; line-height: 1.45; color: #1d1d1f; max-width: 760px; margin: 0 auto; }
header { text-align: center; margin: 10px 0 26px; }
h1.title { font-family: "Helvetica Neue", Arial, sans-serif; font-size: 25pt; margin: 0 0 6px; letter-spacing: -0.3px; }
p.subtitle { font-family: "Helvetica Neue", Arial, sans-serif; font-size: 14pt; color: #257de0; margin: 0 0 10px; font-weight: 600; }
p.author { display: inline; margin: 0 6px; font-size: 11pt; color: #1d1d1f; }
p.date { margin: 6px 0 0; color: #555; font-size: 10pt; }
.affil { font-family: "Helvetica Neue", Arial, sans-serif; font-size: 8.2pt; line-height: 1.4; color: #555; text-align: center; margin: -14px 0 18px; }
.affil p { margin: 0; }
h2 { font-family: "Helvetica Neue", Arial, sans-serif; font-size: 14pt; margin: 22px 0 8px; border-bottom: 1px solid #ddd; padding-bottom: 3px; }
h3 { font-family: "Helvetica Neue", Arial, sans-serif; font-size: 11.5pt; margin: 16px 0 6px; }
table { border-collapse: collapse; font-size: 8.6pt; margin: 10px 0; width: 100%; font-family: "Helvetica Neue", Arial, sans-serif; }
th, td { border-bottom: 1px solid #ddd; padding: 4px 6px; text-align: left; }
th { background: #f4f6f8; }
code { font-size: 9pt; background: #f2f3f5; padding: 1px 3px; border-radius: 3px; }
figure { margin: 14px 0; text-align: center; page-break-inside: avoid; }
figure img { max-width: 100%; }
figcaption { font-size: 9pt; color: #555; margin-top: 4px; }
h2#abstract + p, h2#abstract ~ p:not(h2 ~ h2 ~ p) { }
a { color: #1b64be; text-decoration: none; }
"""


def numbers():
    res = json.load(open(ROOT / "bench" / "results.json"))
    W = res["workloads"]
    tot = lambda side, k: sum(w[side][k] for w in W if side in w)
    st = [w for w in W if w["workload"] == "run"]
    pw, rw = tot("python", "wall_s"), tot("eeg4ai", "wall_s")
    pc, rc = tot("python", "cpu_s"), tot("eeg4ai", "cpu_s")
    pm = max(w["python"]["peak_mib"] for w in W); rm = max(w["eeg4ai"]["peak_mib"] for w in W)
    worst = max(w["accuracy"]["summary"]["worst_max_rel"] for w in W)
    exact_w = [w for w in W if "eeg4ai_exact" in w]
    worst_exact = max([w["accuracy_exact"]["summary"]["worst_max_rel"] for w in exact_w] or [0.0])
    ex_speed = sum(w["python"]["wall_s"] for w in exact_w) / max(sum(w["eeg4ai_exact"]["wall_s"] for w in exact_w), 1e-9)
    feat = [w for w in W if w["workload"] == "recordings"]
    comp = [w["python"].get("compute_s") for w in W]
    h = sum(w["hours"] for w in st)
    rows = ["| workload | Python | eeg4ai | faster | eeg4ai --exact | CPU (Python → eeg4ai) | peak memory (GiB) | worst rel. difference |",
            "|---|---:|---:|---:|---:|---:|---:|---:|"]
    for w in W:
        p, r = w["python"], w["eeg4ai"]
        ex = f"{w['eeg4ai_exact']['wall_s']:.1f} s" if "eeg4ai_exact" in w else "–"
        a = w["accuracy"]["summary"]["worst_max_rel"]
        rows.append(f"| {name(w)}<br><small>{sub(w)}</small> | {p['wall_s']:.1f} s | {r['wall_s']:.1f} s | **{p['wall_s'] / r['wall_s']:.1f}×** | {ex} | "
                    f"{p['cpu_s']:.0f} → {r['cpu_s']:.0f} s | {p['peak_mib'] / 1024:.1f} → {r['peak_mib'] / 1024:.1f} | {'0' if a == 0 else f'{a:.0e}'} |")
    m = res["machine"]
    return {
        "date": res["date"],
        "total_speedup": f"{pw / rw:.1f}", "cpu_ratio": f"{pc / rc:.1f}", "mem_ratio": f"{pm / rm:.1f}",
        "feat_speedup": f"{sum(w['python']['wall_s'] for w in feat) / sum(w['eeg4ai']['wall_s'] for w in feat):.0f}" if feat else "–",
        "values_m": f"{sum(w['accuracy']['summary']['values_compared'] for w in W) / 1e6:.0f}",
        "worst_default": f"{worst:.0e}", "agree_default": agreement(worst),
        "worst_exact": f"{worst_exact:.0e}", "exact_speedup": f"{ex_speed:.1f}",
        "py_total": f"{pw:.0f}", "e4_total": f"{rw:.0f}",
        "compute_speedup": f"{sum(comp) / rw:.1f}" if all(c is not None for c in comp) else "–",
        "one_thread_speedup": f"{pw / sum(w['eeg4ai_1thread']['wall_s'] for w in W):.1f}",
        "study_py_h": f"{sum(w['python']['wall_s'] for w in st) / h * 8000 / 3600:.0f}",
        "study_e4_h": f"{sum(w['eeg4ai']['wall_s'] for w in st) / h * 8000 / 3600:.0f}",
        "machine": f"{m['cpu']}, {m['cores']} cores, {m['ram_gib']} GiB RAM", "repeats": res["repeats"],
        "table_md": "\n".join(rows),
    }


def main():
    md = (HERE / "whitepaper.template.md").read_text().format(**numbers())
    out_md = HERE / "eeg4ai-whitepaper.md"
    out_md.write_text(md)
    css = HERE / "paper.css"
    css.write_text(CSS)
    html = HERE / "eeg4ai-whitepaper.html"
    subprocess.run(["pandoc", str(out_md), "-f", "markdown+lists_without_preceding_blankline", "-s", "--css", css.name, "--resource-path", str(HERE), "-o", str(html),
                    "--metadata", "lang=en"], check=True, cwd=HERE)
    js = f"""
const {{ chromium }} = require('playwright');
(async () => {{
  const b = await chromium.launch(); const p = await b.newPage();
  await p.goto('file://{html}'); await p.waitForLoadState('networkidle');
  await p.pdf({{ path: '{HERE / "eeg4ai-whitepaper.pdf"}', format: 'A4', printBackground: true,
    displayHeaderFooter: true, headerTemplate: '<span></span>',
    footerTemplate: '<div style="font-size:8px;width:100%;text-align:center;color:#888">Cafri, Benninger, Blinder · eeg4ai white paper · <span class="pageNumber"></span></div>',
    margin: {{ top: '16mm', bottom: '18mm', left: '15mm', right: '15mm' }} }});
  await b.close();
}})();
"""
    subprocess.run(["node", "-e", js], check=True)
    print("wrote", out_md, html, HERE / "eeg4ai-whitepaper.pdf")


if __name__ == "__main__":
    main()
