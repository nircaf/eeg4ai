//! Port of `mne.filter.resample(..., method='fft')` (`_resample_fft` + `cuda._fft_resample`).

use super::mne_filter::smart_pad;

fn py_round(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// Resample with `npad` given as an integer (`npad=0` is used by the EDF reader).
pub fn mne_resample_1d(x: &[f64], up: f64, down: f64, npad: usize, _pad: &str) -> Vec<f64> {
    resample_impl(x, up, down, [npad, npad])
}

/// The `[left, right]` padding of `npad='auto'` for a signal of `x_len` samples.
pub fn auto_npads(x_len: usize) -> [usize; 2] {
    let min_add = (x_len / 8).min(100) * 2;
    let total = 2usize.pow(((x_len + min_add) as f64).log2().ceil() as u32) - x_len;
    let npad = total / 2;
    [npad, npad + total % 2]
}

/// Resample with `npad='auto'` (Raw.resample default), window='auto' (boxcar).
pub fn mne_resample_auto(x: &[f64], up: f64, down: f64) -> Vec<f64> {
    resample_impl(x, up, down, auto_npads(x.len()))
}

/// Resample with explicit `[left, right]` padding.
pub fn resample_npads(x: &[f64], up: f64, down: f64, npads: [usize; 2]) -> Vec<f64> {
    resample_impl(x, up, down, npads)
}

/// Padding for resampling a window of a longer signal so that the window's output samples fall
/// exactly on the long signal's output grid. MNE's FFT resample places its grid by rounding
/// `ratio * left_pad`; for a ratio p/q (lowest terms) the sub-sample offset depends only on
/// `left_pad mod 2q` (2q keeps round-half-even ties identical), so the window's left pad is
/// chosen congruent to the full signal's. The total length is a power of two, a multiple of q.
/// Requires the window to start on a multiple of q input samples. `None` if the ratio is not of
/// that exact form (new length not an integer multiple), in which case no window reproduces the grid.
pub fn aligned_window_npads(full_len: usize, win_len: usize, p: usize, q: usize) -> Option<[usize; 2]> {
    let g = auto_npads(full_len);
    let m = 2 * q;
    let mut left = g[0] % m;
    while left < 100 {
        left += m;
    }
    let orig = (win_len + left + 100).next_power_of_two();
    if orig % q != 0 || (2usize.pow(((full_len + g[0] + g[1]) as f64).log2().round() as u32)) % q != 0 {
        return None;
    }
    let _ = p;
    Some([left, orig - win_len - left])
}

fn resample_impl(x: &[f64], up: f64, down: f64, npads: [usize; 2]) -> Vec<f64> {
    use crate::yasa::pocketfft::{hc2r_inplace, r2hc_inplace};
    let ratio = up / down;
    let x_len = x.len();
    let final_len = py_round(ratio * x_len as f64).max(1) as usize;
    if x_len == 0 {
        return vec![];
    }
    let orig_len = x_len + npads[0] + npads[1];
    let new_len = py_round(ratio * orig_len as f64).max(1) as usize;
    let rem0 = py_round(ratio * npads[0] as f64);
    let rem1 = new_len as i64 - final_len as i64 - rem0;
    // boxcar window: W = ones * new_len/orig_len, then symmetrised (no-op for constant W)
    let w = new_len as f64 / orig_len as f64;
    // Forward FFT in place on the padded signal (pocketfft packed layout), then build the
    // packed spectrum of length new_len directly: the same multiplications, in the same order,
    // as rfft -> x[nyq] *= f -> x *= W -> irfft, without the complex intermediates.
    let mut t = smart_pad(x, npads[0], npads[1]);
    let old_len = t.len();
    r2hc_inplace(&mut t);
    let shorter = new_len < old_len;
    let use_len = if shorter { new_len } else { old_len };
    let n_bins_old = old_len / 2 + 1;
    let nyq = if use_len % 2 == 0 && use_len / 2 < n_bins_old { Some(use_len / 2) } else { None };
    let fnyq = if shorter { 2.0 } else { 0.5 };
    let rfft_len_w = orig_len / 2 + 1;
    let bin = |k: usize| -> (f64, f64) {
        if k >= n_bins_old {
            return (0.0, 0.0);
        }
        let (mut re, mut im) = if k == 0 {
            (t[0], 0.0)
        } else if 2 * k < old_len {
            (t[2 * k - 1], t[2 * k])
        } else {
            (t[2 * k - 1], 0.0) // Nyquist of an even-length transform
        };
        if nyq == Some(k) {
            re *= fnyq;
            im *= fnyq;
        }
        if k < rfft_len_w {
            re *= w;
            im *= w;
        }
        (re, im)
    };
    let mut y = vec![0.0f64; new_len];
    y[0] = bin(0).0;
    let (mut i, mut k) = (1usize, 1usize);
    while i + 1 < new_len {
        let (re, im) = bin(k);
        y[i] = re;
        y[i + 1] = im;
        i += 2;
        k += 1;
    }
    if i < new_len {
        y[i] = bin(k).0;
    }
    drop(t);
    hc2r_inplace(&mut y);
    if rem0 > 0 || rem1 > 0 {
        let a = rem0.max(0) as usize;
        let b = (y.len() as i64 - rem1) as usize;
        y.copy_within(a..b, 0);
        y.truncate(b - a);
        y.shrink_to_fit();
    }
    y
}

/// `_resample_stim_channels`
pub fn resample_stim(x: &[f64], up: f64, down: f64) -> Vec<f64> {
    let n = x.len();
    let ratio = up / down;
    let rn = py_round(n as f64 * ratio) as usize;
    let picks: Vec<usize> = (0..rn).map(|i| ((i as f64 / ratio) as usize).min(n - 1)).collect();
    (0..rn)
        .map(|i| {
            let a = picks[i];
            let b = if i + 1 < rn { picks[i + 1] } else { n };
            let win = &x[a..b.max(a)];
            win.iter().copied().find(|&v| v != 0.0).unwrap_or(x[a])
        })
        .collect()
}
