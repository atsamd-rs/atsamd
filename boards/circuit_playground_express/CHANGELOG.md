# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.12.2](https://github.com/atsamd-rs/atsamd/compare/circuit_playground_express-0.12.1...circuit_playground_express-0.12.2) - 2026-12-10

### Refactored

- Formatting and fix clippy lints ([#1020](https://github.com/atsamd-rs/atsamd/pull/1020))

## [0.12.1](https://github.com/atsamd-rs/atsamd/compare/circuit_playground_express-0.12.0...circuit_playground_express-0.12.1) - 2025-12-29

### Dependencies

- *(circuit-playground-express)* Add RTIC support for CPE ([#966](https://github.com/atsamd-rs/atsamd/pull/966))

### Other

- fix a few clippy errors for circuit-playground-express
- Improve cpe examples

## [0.12.0](https://github.com/atsamd-rs/atsamd/compare/circuit_playground_express-0.11.1...circuit_playground_express-0.12.0) - 2025-11-20

### Dependencies

- *(circuit-playground-express)* Update dependencies and HAL to 0.23.0 ([#953](https://github.com/atsamd-rs/atsamd/pull/953))

## [0.11.1](https://github.com/atsamd-rs/atsamd/compare/circuit_playground_express-0.11.0...circuit_playground_express-0.11.1) - 2024-10-17

### Added

- Add aliases for accel I2C pins ([#567](https://github.com/atsamd-rs/atsamd/pull/567))

### Refactored

- Remove build profiles from Cargo.toml ([#762](https://github.com/atsamd-rs/atsamd/pull/762))
- update path of Cargo config  ([#749](https://github.com/atsamd-rs/atsamd/pull/749))

### Other

- Remove HAL path dependency -> board is Tier 2 ([#557](https://github.com/atsamd-rs/atsamd/pull/557))

## v0.11.0

- added the `neopixel_rainbow` example
- remove extraneous `embedded-hal` dependencies from BSPs
- cleanup `cortex_m` dependency
- removed unnecessary dependency on `nb` (#510)
- changed pin naming to follow the labels on the board more closely
- added support for UART
- added support for USB
- added support for the SPI bus on A1, A2, A3

---

Changelog tracking started at v0.10.0
