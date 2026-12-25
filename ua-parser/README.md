[![Build status](https://img.shields.io/github/actions/workflow/status/ua-parser/uap-rust/rust.yml?label=CI)](https://github.com/ua-parser/uap-rust/actions/workflows/rust.yml)
[![Crates.io](https://img.shields.io/crates/v/ua-parser.svg)](https://crates.io/crates/ua-parser)
[![docs.rs](https://img.shields.io/docsrs/ua-parser)](https://docs.rs/ua-parser/)

# User Agent Parser

This module implements the [browserscope / uap
standard](https://github.com/ua-parser/uap-core) for rust, allowing
the extraction of various metadata from user agents.

The browserscope standard is data-oriented, with [`regexes.yaml`]
specifying the matching and extraction from user-agent strings. This
library implements the maching protocols and provides various types to
make loading the dataset easier, however it does *not* provide the
data itself, to avoid dependencies on serialization libraries or
constrain loading.

## Dataset loading

The crate does not provide any sort of precompiled data file, or
dedicated loader, however [`Regexes`] implements
[`serde::Deserialize`] and can load a [`regexes.yaml`] file or any
format-preserving conversion thereof (e.g. loading from json or cbor
might be preferred if the application already depends on one of
those):

```no_run
# let ua_str = "";
let f = std::fs::File::open("regexes.yaml")?;
let regexes: ua_parser::Regexes = serde_yaml::from_reader(f)?;
let extractor = ua_parser::Extractor::try_from(regexes)?;

# Ok::<(), Box<dyn std::error::Error>>(())
```

All the data-description structures are also Plain Old Data, so they
can be embedded in the application directly e.g. via a build script:

``` rust
let parsers = vec![
    ua_parser::user_agent::Parser {
        regex: "foo".into(),
        family_replacement: Some("bar".into()),
        ..Default::default()
    }
];
```
## Extraction

The crate provides the ability to either extract individual
information sets (user agent — browser, OS, and device) or extract all
three in a single call.

The three infosets are are independent and non-overlapping so while
the full extractor may be convenient if only one is needed a complete
extraction is unnecessary overhead, and the extractors themselves are
somewhat costly to create and take up memory.

### Complete Extractor

For the complete extractor, it is simply converted from the
[`Regexes`] structure. The resulting [`Extractor`] embeds all three
module-level extractors as attributes, and [`Extractor::extract`]-s
into a 3-uple of `ValueRef`s.


### Individual Extractors

The individual extractors are in the [`user_agent`], [`os`], and
[`device`] modules, the three modules follow the exact same model:

- a `Parser` struct which specifies individual parser configurations,
  used as inputs to the `Builder`
- a `Builder`, into which the relevant parsers can be `push`-ed
- an `Extractor` created from the `Builder`, from which the user can
  `extract` a `ValueRef`
- the `ValueRef` result of data extraction, which may borrow from (and
  is thus lifetime-bound to) the `Parser` substitution data and the
  user agent string it was extracted from
- for convenience, an owned `Value` variant of the `ValueRef`

``` rust
use ua_parser::os::{Builder, Parser, ValueRef};

let e = Builder::new()
    .push(Parser {
        regex: r"(Android)[ \-/](\d+)(?:\.(\d+)|)(?:[.\-]([a-z0-9]+)|)".into(),
        ..Default::default()
    })?
    .push(Parser {
        regex: r"(Android) Donut".into(),
        os_v1_replacement: Some("1".into()),
        os_v2_replacement: Some("2".into()),
        ..Default::default()
    })?
    .push(Parser {
        regex: r"(Android) Eclair".into(),
        os_v1_replacement: Some("2".into()),
        os_v2_replacement: Some("1".into()),
        ..Default::default()
    })?
    .push(Parser {
        regex: r"(Android) Froyo".into(),
        os_v1_replacement: Some("2".into()),
        os_v2_replacement: Some("2".into()),
        ..Default::default()
    })?
    .push(Parser {
        regex: r"(Android) Gingerbread".into(),
        os_v1_replacement: Some("2".into()),
        os_v2_replacement: Some("3".into()),
        ..Default::default()
    })?
    .push(Parser {
        regex: r"(Android) Honeycomb".into(),
        os_v1_replacement: Some("3".into()),
       ..Default::default()
    })?
    .push(Parser {
        regex: r"(Android) (\d+);".into(),
        ..Default::default()
    })?
    .build()?;

assert_eq!(
    e.extract("Android Donut"),
    Some(ValueRef {
        os: "Android".into(),
        major: Some("1".into()),
        minor: Some("2".into()),
        ..Default::default()
    }),
);
assert_eq!(
    e.extract("Android 15"),
    Some(ValueRef { os: "Android".into(), major: Some("15".into()), ..Default::default()}),
);
assert_eq!(
    e.extract("ZuneWP7"),
    None,
);
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Performances

That I know, uap-rust is the fastest processor of the uap-core system / ruleset[^0]:

||uap-rust|uap-cpp|
|-|-:|-:|
|dailymotion[^1] x10, total|5.815s|26.184s|
|dailymotion, per ua|7µs|35µs|
|sample2[^2] x1, total|951.317s|3693.64s|
|sample2, per ua|5µs|21µs|

Run was performed using:

- regexes.yaml from ua-parser/uap-core@73e7340c3ed8055051607b296bf46ead7aa5f19e
- ua-parser/uap-cpp@bc4494ccd1a7ff474d13b5c3e3cf37a6d2c72f52

## Caching

`uap-rust` does not include caching, but it is easy enough to wrap a cache around its invocation. Although unlike
some other implementations, because `uap-rust` tries very hard to borrow from the ruleset or the input caching
implies additional allocations, which at low hit rates makes the strategy somewhat more dubious.

||no cache|[moka]|[mini-moka]|
|-|-:|-:|-:|
|dailymotion[^1] x10|5.815s|3.894s|3.998s|
|sample2[^2] x1|951.317s|120.150s|150.515s|

[^0]: all performance numbers from a 2021 16" macbook pro with an m1 pro running 27.3.1

[^1]: a dataset provided by @DailyMats a few years back, can be found in regex-filtered/samples/useragents.txt, it's
  composed of 75158 user agents, of which 20322 (27%) are unique and 13373 (17.80%) are only found once, it is a pretty
  slow trace and especially hard on caches (belady 50% hit rate is at a cache size of 500)

[^2]: an unpublished dataset because it's a massive 174 million user agents, of which 3917851 (2.25%) are unique, and
  1515396 (0.87%) are only found once, it is extremely cache friendly (belady hit rate is already 68% at size 10), it
  takes about 21GB of RAM (this machine has 32 so doesn't need to swap)

[`regexes.yaml`]: https://github.com/ua-parser/uap-core/blob/master/regexes.yaml
[moka]: https://github.com/moka-rs/moka
[mini-moka]: https://github.com/moka-rs/mini-moka