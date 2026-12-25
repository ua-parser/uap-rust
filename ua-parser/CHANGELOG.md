# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.3](https://github.com/ua-parser/uap-rust/compare/ua-parser-v0.2.2...ua-parser-v0.2.3) - 2026-12-25

### Added

- `Scratchpad` API (reusable match buffers), this turns out to be of relatively little use so far
- badges to readme

### Other

- Update regex-filtered to [0.2.2](../regex-filtered/CHANGELOG.md#022---2026-12-25),
  which brings in several small improvements to throughput and memory use.

## [0.2.2](https://github.com/ua-parser/uap-rust/compare/ua-parser-v0.2.1...ua-parser-v0.2.2) - 2026-03-19

### Added

- `Value` and `ValueRef` derive `Clone` (#40)

### Other

- Update to edition 2024
