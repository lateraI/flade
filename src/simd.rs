use std::sync::OnceLock;

#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuFeatures {
    pub avx2: bool,
    pub sse2: bool,
}

impl CpuFeatures {
    pub fn detect() -> Self {
        static FEATURES: OnceLock<CpuFeatures> = OnceLock::new();
        *FEATURES.get_or_init(Self::detect_uncached)
    }

    fn detect_uncached() -> Self {
        #[cfg(target_arch = "x86_64")]
        {
            Self {
                avx2: is_x86_feature_detected!("avx2"),
                sse2: is_x86_feature_detected!("sse2"),
            }
        }

        #[cfg(not(target_arch = "x86_64"))]
        {
            Self {
                avx2: false,
                sse2: false,
            }
        }
    }
}

pub(crate) fn left_side_to_right(left: &[i32], right: &mut [i32], features: CpuFeatures) {
    #[cfg(target_arch = "x86_64")]
    {
        if features.avx2 && left.len().min(right.len()) >= 8 {
            unsafe {
                left_side_to_right_avx2(left, right);
            }
            return;
        }
    }

    left_side_to_right_scalar(left, right);
}

pub(crate) fn right_side_to_left(side: &mut [i32], right: &[i32], features: CpuFeatures) {
    #[cfg(target_arch = "x86_64")]
    {
        if features.avx2 && side.len().min(right.len()) >= 8 {
            unsafe {
                right_side_to_left_avx2(side, right);
            }
            return;
        }
    }

    right_side_to_left_scalar(side, right);
}

pub(crate) fn mid_side_restore(mid: &mut [i32], side: &mut [i32], features: CpuFeatures) {
    #[cfg(target_arch = "x86_64")]
    {
        if features.avx2 && mid.len().min(side.len()) >= 8 {
            unsafe {
                mid_side_restore_avx2(mid, side);
            }
            return;
        }
    }

    mid_side_restore_scalar(mid, side);
}

fn left_side_to_right_scalar(left: &[i32], right: &mut [i32]) {
    for (left_sample, right_sample) in left.iter().zip(right.iter_mut()) {
        *right_sample = *left_sample - *right_sample;
    }
}

fn right_side_to_left_scalar(side: &mut [i32], right: &[i32]) {
    for (side_sample, right_sample) in side.iter_mut().zip(right.iter()) {
        *side_sample += *right_sample;
    }
}

fn mid_side_restore_scalar(mid: &mut [i32], side: &mut [i32]) {
    for (mid_sample, side_sample) in mid.iter_mut().zip(side.iter_mut()) {
        let mid_value = i64::from(*mid_sample);
        let side_value = i64::from(*side_sample);
        let doubled_mid = (mid_value << 1) | (side_value & 1);
        *mid_sample = ((doubled_mid + side_value) >> 1) as i32;
        *side_sample = ((doubled_mid - side_value) >> 1) as i32;
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn left_side_to_right_avx2(left: &[i32], right: &mut [i32]) {
    unsafe {
        let len = left.len().min(right.len());
        let mut index = 0usize;

        while index + 8 <= len {
            let left_values = _mm256_loadu_si256(left.as_ptr().add(index) as *const __m256i);
            let right_values = _mm256_loadu_si256(right.as_ptr().add(index) as *const __m256i);
            let restored = _mm256_sub_epi32(left_values, right_values);
            _mm256_storeu_si256(right.as_mut_ptr().add(index) as *mut __m256i, restored);
            index += 8;
        }

        for position in index..len {
            right[position] = left[position] - right[position];
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn right_side_to_left_avx2(side: &mut [i32], right: &[i32]) {
    unsafe {
        let len = side.len().min(right.len());
        let mut index = 0usize;

        while index + 8 <= len {
            let side_values = _mm256_loadu_si256(side.as_ptr().add(index) as *const __m256i);
            let right_values = _mm256_loadu_si256(right.as_ptr().add(index) as *const __m256i);
            let restored = _mm256_add_epi32(side_values, right_values);
            _mm256_storeu_si256(side.as_mut_ptr().add(index) as *mut __m256i, restored);
            index += 8;
        }

        for position in index..len {
            side[position] += right[position];
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn mid_side_restore_avx2(mid: &mut [i32], side: &mut [i32]) {
    unsafe {
        let len = mid.len().min(side.len());
        let mask = _mm256_set1_epi32(1);
        let mut index = 0usize;

        while index + 8 <= len {
            let mid_values = _mm256_loadu_si256(mid.as_ptr().add(index) as *const __m256i);
            let side_values = _mm256_loadu_si256(side.as_ptr().add(index) as *const __m256i);
            let doubled = _mm256_slli_epi32::<1>(mid_values);
            let doubled_mid = _mm256_or_si256(doubled, _mm256_and_si256(side_values, mask));
            let left_values = _mm256_srai_epi32::<1>(_mm256_add_epi32(doubled_mid, side_values));
            let right_values = _mm256_srai_epi32::<1>(_mm256_sub_epi32(doubled_mid, side_values));

            _mm256_storeu_si256(mid.as_mut_ptr().add(index) as *mut __m256i, left_values);
            _mm256_storeu_si256(side.as_mut_ptr().add(index) as *mut __m256i, right_values);
            index += 8;
        }

        for position in index..len {
            let mid_value = i64::from(mid[position]);
            let side_value = i64::from(side[position]);
            let doubled_mid = (mid_value << 1) | (side_value & 1);
            mid[position] = ((doubled_mid + side_value) >> 1) as i32;
            side[position] = ((doubled_mid - side_value) >> 1) as i32;
        }
    }
}

#[inline]
pub(crate) fn lpc_dot(samples: &[i32], coefficients: &[i32], features: CpuFeatures) -> i64 {
    if samples.len() == 8 && coefficients.len() == 8 {
        return lpc_dot_8(samples, coefficients);
    }

    #[cfg(target_arch = "x86_64")]
    {
        if features.avx2 && samples.len().min(coefficients.len()) >= 16 {
            return unsafe { lpc_dot_avx2(samples, coefficients) };
        }
    }

    lpc_dot_scalar(samples, coefficients)
}

#[inline]
fn lpc_dot_8(samples: &[i32], coefficients: &[i32]) -> i64 {
    let s: &[i32; 8] = samples.try_into().unwrap();
    let c: &[i32; 8] = coefficients.try_into().unwrap();

    i64::from(s[0]) * i64::from(c[0])
        + i64::from(s[1]) * i64::from(c[1])
        + i64::from(s[2]) * i64::from(c[2])
        + i64::from(s[3]) * i64::from(c[3])
        + i64::from(s[4]) * i64::from(c[4])
        + i64::from(s[5]) * i64::from(c[5])
        + i64::from(s[6]) * i64::from(c[6])
        + i64::from(s[7]) * i64::from(c[7])
}

#[inline]
fn lpc_dot_scalar(samples: &[i32], coefficients: &[i32]) -> i64 {
    let len = samples.len().min(coefficients.len());
    let mut sum0 = 0i64;
    let mut sum1 = 0i64;
    let mut sum2 = 0i64;
    let mut sum3 = 0i64;
    let mut index = 0usize;

    while index + 4 <= len {
        sum0 += i64::from(samples[index]) * i64::from(coefficients[index]);
        sum1 += i64::from(samples[index + 1]) * i64::from(coefficients[index + 1]);
        sum2 += i64::from(samples[index + 2]) * i64::from(coefficients[index + 2]);
        sum3 += i64::from(samples[index + 3]) * i64::from(coefficients[index + 3]);
        index += 4;
    }

    while index < len {
        sum0 += i64::from(samples[index]) * i64::from(coefficients[index]);
        index += 1;
    }

    sum0 + sum1 + sum2 + sum3
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn lpc_dot_avx2(samples: &[i32], coefficients: &[i32]) -> i64 {
    unsafe {
        let len = samples.len().min(coefficients.len());
        let mut accumulator = _mm256_setzero_si256();
        let mut index = 0usize;

        while index + 8 <= len {
            let sample_values = _mm256_loadu_si256(samples.as_ptr().add(index) as *const __m256i);
            let coefficient_values =
                _mm256_loadu_si256(coefficients.as_ptr().add(index) as *const __m256i);

            let even_products = _mm256_mul_epi32(sample_values, coefficient_values);
            let sample_odd = _mm256_srli_epi64::<32>(sample_values);
            let coefficient_odd = _mm256_srli_epi64::<32>(coefficient_values);
            let odd_products = _mm256_mul_epi32(sample_odd, coefficient_odd);

            accumulator =
                _mm256_add_epi64(accumulator, _mm256_add_epi64(even_products, odd_products));
            index += 8;
        }

        let mut lanes = [0i64; 4];
        _mm256_storeu_si256(lanes.as_mut_ptr() as *mut __m256i, accumulator);
        let mut sum = lanes[0] + lanes[1] + lanes[2] + lanes[3];

        for position in index..len {
            sum += i64::from(samples[position]) * i64::from(coefficients[position]);
        }

        sum
    }
}

pub fn peak_amplitude(channels: &[Vec<i32>], features: CpuFeatures) -> u32 {
    let mut peak = 0u32;
    for channel in channels {
        let channel_peak = peak_channel(channel, features);
        if channel_peak > peak {
            peak = channel_peak;
        }
    }
    peak
}

fn peak_channel(samples: &[i32], features: CpuFeatures) -> u32 {
    #[cfg(target_arch = "x86_64")]
    {
        if features.avx2 && samples.len() >= 8 {
            return unsafe { peak_channel_avx2(samples) };
        }
    }

    peak_channel_scalar(samples)
}

fn peak_channel_scalar(samples: &[i32]) -> u32 {
    let mut peak = 0u32;
    for &sample in samples {
        peak = peak.max(sample.unsigned_abs());
    }
    peak
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn peak_channel_avx2(samples: &[i32]) -> u32 {
    unsafe {
        let len = samples.len();
        let mut accumulator = _mm256_setzero_si256();
        let mut index = 0usize;

        while index + 8 <= len {
            let values = _mm256_loadu_si256(samples.as_ptr().add(index) as *const __m256i);
            let magnitudes = _mm256_abs_epi32(values);
            accumulator = _mm256_max_epu32(accumulator, magnitudes);
            index += 8;
        }

        let mut lanes = [0u32; 8];
        _mm256_storeu_si256(lanes.as_mut_ptr() as *mut __m256i, accumulator);
        let mut peak = 0u32;
        for lane in lanes {
            peak = peak.max(lane);
        }

        while index < len {
            peak = peak.max(samples[index].unsigned_abs());
            index += 1;
        }
        peak
    }
}
