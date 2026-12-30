use std::hint::black_box;
use std::time::Instant;

fn run(n: usize, selected: usize, fast: bool) -> f64 {
    let mut rng = 91234987u64;
    let start = Instant::now();
    let mut total = 0f32;
    for _ in 0..200_000 {
        let mut values: Vec<f32> = (0..n).map(|_| {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (rng >> 40) as f32 / (1u64 << 24) as f32
        }).collect();
        total += if fast {
            *values.select_nth_unstable_by(selected, f32::total_cmp).1
        } else {
            values.sort_by(f32::total_cmp);
            values[selected]
        };
    }
    black_box(total);
    start.elapsed().as_secs_f64() * 1000.0
}

fn main() {
    for (n, selected) in [(10, 3), (30, 14), (59, 29)] {
        let mut before = Vec::new();
        let mut after = Vec::new();
        for _ in 0..9 {
            before.push(run(n, selected, false));
            after.push(run(n, selected, true));
        }
        before.sort_by(f64::total_cmp);
        after.sort_by(f64::total_cmp);
        println!("n={n}: sort={:.2} ms select={:.2} ms reduction={:.1}%", before[4], after[4], (1.0 - after[4] / before[4]) * 100.0);
    }
}
