use clap::Parser;
use regex_filtered::Scratchpad;
use std::fmt::Formatter;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;

#[derive(Parser, Debug)]
struct Args {
    /// regexes.yaml file to parse the data file with
    regexes: PathBuf,
    /// user agents file
    user_agents: PathBuf,
    /// number of repetitions through the user agent file
    #[arg(short, long, default_value_t = 1)]
    repetitions: usize,
    /// whether to allocate for each extraction (default) or allocate a single buffer reused across
    /// extractions
    #[arg(long, action)]
    buffer: bool,
    /// cache implementation to use
    #[arg(long, short, default_value_t = Caching::None)]
    cache: Caching,
}

#[derive(Debug, Clone)]
enum Caching {
    None,
    Moka,
    MiniMoka,
}
impl std::str::FromStr for Caching {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "none" => Ok(Self::None),
            "moka" => Ok(Self::Moka),
            "mini-moka" => Ok(Self::MiniMoka),
            _ => Err(format!("unknown cache type {s}")),
        }
    }
}
impl std::fmt::Display for Caching {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Caching::None => f.write_str("none"),
            Caching::Moka => f.write_str("moka"),
            Caching::MiniMoka => f.write_str("mini-moka"),
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Args {
        regexes,
        user_agents,
        repetitions,
        buffer,
        cache,
    } = Args::parse();

    let f = std::fs::File::open(regexes)?;
    let r = ua_parser::Extractor::try_from(serde_yaml::from_reader::<_, ua_parser::Regexes>(f)?)?;

    let uas = BufReader::new(std::fs::File::open(user_agents)?)
        .lines()
        .collect::<Result<Vec<String>, _>>()?;

    let duration = std::time::Instant::now();
    match (cache, buffer) {
        (Caching::None, false) => run(repetitions, &uas, |ua| ().handle(ua, &r)),
        (Caching::None, true) => {
            let mut sc = r.scratchpad();
            run(repetitions, &uas, |ua| ().handle(ua, (&r, &mut sc)))
        }
        (Caching::Moka, false) => {
            let cache = moka::sync::Cache::new(1000);
            run(repetitions, &uas, |ua| cache.handle(ua, &r))
        }
        (Caching::Moka, true) => {
            let mut sc = r.scratchpad();
            let cache = moka::sync::Cache::new(1000);
            run(repetitions, &uas, |ua| cache.handle(ua, (&r, &mut sc)))
        }
        (Caching::MiniMoka, false) => {
            let cache = mini_moka::sync::Cache::new(1000);
            run(repetitions, &uas, |ua| cache.handle(ua, &r))
        }
        (Caching::MiniMoka, true) => {
            let mut sc = r.scratchpad();
            let cache = mini_moka::sync::Cache::new(1000);
            run(repetitions, &uas, |ua| cache.handle(ua, (&r, &mut sc)))
        }
    }

    let elapsed = duration.elapsed();
    println!("Lines: {}", repetitions * uas.len());
    println!("Total time: {elapsed:?}");
    println!(
        "{}µs / line",
        elapsed.as_micros() / (repetitions * uas.len()) as u128
    );

    Ok(())
}

type Values = (
    Option<ua_parser::user_agent::Value>,
    Option<ua_parser::os::Value>,
    Option<ua_parser::device::Value>,
);
type ValueRefs<'a> = (
    Option<ua_parser::user_agent::ValueRef<'a>>,
    Option<ua_parser::os::ValueRef<'a>>,
    Option<ua_parser::device::ValueRef<'a>>,
);

trait Extractor {
    fn extract<'a>(&'a mut self, ua: &'a str) -> ValueRefs<'a>;
}
impl<'s> Extractor for &'s ua_parser::Extractor<'static> {
    fn extract<'a>(&'a mut self, ua: &'a str) -> ValueRefs<'a> {
        ua_parser::Extractor::extract(self, ua)
    }
}
impl<'s> Extractor for (&'s ua_parser::Extractor<'static>, &'s mut Scratchpad) {
    fn extract<'a>(&'a mut self, ua: &'a str) -> ValueRefs<'a> {
        ua_parser::Extractor::extract_with_scratch(&self.0, ua, &mut self.1)
    }
}

#[inline]
fn run(n: usize, uas: &[String], mut f: impl FnMut(&String)) {
    for _ in 0..n {
        for ua in uas {
            f(ua)
        }
    }
}

trait Cache {
    #[inline]
    fn handle(&self, ua: &String, mut e: impl Extractor) {
        if let Some(_) = self.get(ua) {
        } else {
            let (a, o, d) = e.extract(ua);
            self.insert(
                ua.to_string(),
                (
                    a.as_ref().cloned().map(|v| v.into_owned()),
                    o.as_ref().cloned().map(|v| v.into_owned()),
                    d.as_ref().cloned().map(|v| v.into_owned()),
                ),
            );
            drop((a, o, d));
        }
    }
    fn get(&self, key: &String) -> Option<Values>;
    fn insert(&self, key: String, value: Values);
}
impl Cache for () {
    #[inline]
    fn handle(&self, ua: &String, mut e: impl Extractor) {
        drop(e.extract(ua))
    }

    fn get(&self, _: &String) -> Option<Values> {
        unreachable!()
    }
    fn insert(&self, _: String, _: Values) {
        unreachable!()
    }
}
impl Cache for moka::sync::Cache<String, Values> {
    #[inline]
    fn get(&self, key: &String) -> Option<Values> {
        moka::sync::Cache::get(self, key)
    }
    #[inline]
    fn insert(&self, key: String, value: Values) {
        moka::sync::Cache::insert(self, key, value)
    }
}
impl Cache for mini_moka::sync::Cache<String, Values> {
    #[inline]
    fn get(&self, key: &String) -> Option<Values> {
        mini_moka::sync::Cache::get(self, key)
    }
    #[inline]
    fn insert(&self, key: String, value: Values) {
        mini_moka::sync::Cache::insert(self, key, value)
    }
}
