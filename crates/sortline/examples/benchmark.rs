//! Measures accuracy and speed on labelled messages.
//!
//! Usage: `cargo run --release --example benchmark -- <train.tsv> <test.tsv> [examples per intent]`
//!
//! Lines are `label<TAB>text`. Test labels that are not in the training file count as
//! messages that belong to no intent.

use std::{collections::HashMap, env, error::Error, fs, time::Instant};

use sortline::{Classifier, Intent};

fn load(path: &str) -> Result<Vec<(String, String)>, Box<dyn Error>> {
    let content = fs::read_to_string(path)?;
    let split = |line: &str| {
        let (label, text) = line.split_once('\t')?;
        Some((label.to_owned(), text.to_owned()))
    };
    content
        .lines()
        .map(|line| split(line).ok_or_else(|| "expected label<TAB>text".into()))
        .collect()
}

fn percent(part: usize, whole: usize) -> f64 {
    100.0 * part as f64 / whole.max(1) as f64
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().collect();
    let [_, train, test, rest @ ..] = args.as_slice() else {
        return Err("usage: benchmark <train.tsv> <test.tsv> [examples per intent]".into());
    };
    let limit: usize = rest.first().map_or(Ok(10), |n| n.parse())?;

    let mut labels: HashMap<String, usize> = HashMap::new();
    let mut examples: Vec<Vec<String>> = Vec::new();
    for (label, text) in load(train)? {
        let index = *labels.entry(label).or_insert(examples.len());
        if index == examples.len() {
            examples.push(Vec::new());
        }
        if examples[index].len() < limit {
            examples[index].push(text);
        }
    }
    let intents: Vec<Intent> = examples.into_iter().map(Intent::new).collect();
    let start = Instant::now();
    let classifier = Classifier::new(&intents)?;
    println!(
        "{} intents, {limit} examples: ready in {:.1?}",
        intents.len(),
        start.elapsed()
    );

    let test = load(test)?;
    let mut times = Vec::with_capacity(test.len());
    let (mut inside, mut outside) = (Vec::new(), Vec::new());
    for (label, text) in &test {
        let start = Instant::now();
        let confidence = classifier.classify(text);
        times.push(start.elapsed());
        let (best, top) = confidence
            .into_iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or("no intents")?;
        match labels.get(label) {
            Some(&expected) => inside.push((top, best == expected)),
            None => outside.push(top),
        }
    }
    times.sort_unstable();
    let (median, p99) = (times[times.len() / 2], times[times.len() * 99 / 100]);
    println!("classify: median {median:.1?}, p99 {p99:.1?}");

    let correct = inside.iter().filter(|(_, correct)| *correct).count();
    println!(
        "right intent on top: {:.1}%",
        percent(correct, inside.len())
    );
    println!(
        "threshold  routed  right when routed  unrelated stopped (of {})",
        outside.len()
    );
    for threshold in [0.3, 0.4, 0.5, 0.6, 0.7, 0.8] {
        let routed: Vec<_> = inside.iter().filter(|(top, _)| *top >= threshold).collect();
        let right = routed.iter().filter(|(_, correct)| *correct).count();
        let stopped = outside.iter().filter(|top| **top < threshold).count();
        println!(
            "{threshold:9}  {:5.1}%  {:16.1}%  {:16.1}%",
            percent(routed.len(), inside.len()),
            percent(right, routed.len()),
            percent(stopped, outside.len()),
        );
    }
    Ok(())
}
