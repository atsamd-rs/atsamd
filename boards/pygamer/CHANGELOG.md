# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.16.5](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.16.4...pygamer-0.16.5) - 2026-12-02

### Refactored

- Formatting and fix clippy lints ([#1020](https://github.com/atsamd-rs/atsamd/pull/1020))

## [0.16.4](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.16.3...pygamer-0.16.4) - 2026-08-09

### Other

- updated the following local packages: atsamd-hal

## [0.16.3](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.16.2...pygamer-0.16.3) - 2026-03-02

### Other

- updated the following local packages: atsamd-hal

## [0.16.2](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.16.1...pygamer-0.16.2) - 2026-02-20

### Other

- updated the following local packages: atsamd-hal

## [0.16.1](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.16.0...pygamer-0.16.1) - 2025-12-29

### Other

- updated the following local packages: atsamd-hal

## [0.16.0](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.15.2...pygamer-0.16.0) - 2025-11-19

### Changed

- [**breaking**] Gate undocumented chip features behind the `undoc-features` Cargo feature ([#956](https://github.com/atsamd-rs/atsamd/pull/956))

## [0.15.2](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.15.1...pygamer-0.15.2) - 2025-06-26

### Other

- updated the following local packages: atsamd-hal

## [0.15.1](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.15.0...pygamer-0.15.1) - 2025-06-22

### Other

- updated the following local packages: atsamd-hal

## [0.15.0](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.14.4...pygamer-0.15.0) - 2025-05-08

### Added

- Refactor IoSet trait using sorted HList

### Removed

- Removed neopixel examples ([#814](https://github.com/atsamd-rs/atsamd/pull/814))

### Other

- updated the following local packages: atsamd-hal

## [0.14.4](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.14.3...pygamer-0.14.4) - 2025-05-07

### Other

- updated the following local packages: atsamd-hal

## [0.14.3](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.14.2...pygamer-0.14.3) - 2025-04-22

### Other

- updated the following local packages: atsamd-hal

## [0.14.2](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.14.1...pygamer-0.14.2) - 2025-04-12

### Other

- updated the following local packages: atsamd-hal

## [0.14.1](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.14.0...pygamer-0.14.1) - 2025-01-31

### Dependencies

- *(pygamer)* Upgrade some `pygamer` BSP dependencies (#815)

### Examples

- Updates all Tier 1 BSP examples to use RTIC v2 and the RTC monotonic where applicable (#817)

## [0.14.0](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.13.1...pygamer-0.14.0) - 2025-01-13

### Other

- updated the following local packages: atsamd-hal

## [0.13.1](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.13.0...pygamer-0.13.1) - 2024-12-11

### Examples

- *(pygamer)* Restore neopixel examples using SPI driver

## [0.13.0](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.12.0...pygamer-0.13.0) - 2024-11-28

### Added

- [**breaking**] Add async support for many peripherals ([#635](https://github.com/atsamd-rs/atsamd/pull/635))

## [0.12.0](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.11.0...pygamer-0.12.0) - 2024-11-17

### Other

- *(pygamer)* [**breaking**] Upgrade `pygamer` BSP display driver and graphics dependencies ([#777](https://github.com/atsamd-rs/atsamd/pull/777))

## [0.11.0](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.10.0...pygamer-0.11.0) - 2024-10-30

### Other

- *(pygamer)* [**breaking**] Update pygamer HAL dependency to 0.18 and promote to Tier 1 status ([#766](https://github.com/atsamd-rs/atsamd/pull/766))

## [0.10.0](https://github.com/atsamd-rs/atsamd/compare/pygamer-0.9.0...pygamer-0.10.0) - 2024-10-17

### Refactored

- update path of Cargo config ([#749](https://github.com/atsamd-rs/atsamd/pull/749)) 
- Remove build profiles from Cargo.toml ([#762](https://github.com/atsamd-rs/atsamd/pull/762))

### Removed

- **[breaking]**Temporary removal of neopixel support and examples (which are currently unreliable) ([#750](https://github.com/atsamd-rs/atsamd/pull/750))

### Dependencies

- **[breaking]** Update HAL dependency to `0.17` ([#750](https://github.com/atsamd-rs/atsamd/pull/750))

## v0.9.0

- update to `atsamd-hal-0.14` and other latest dependencies (#564)
- remove extraneous `embedded-hal` dependencies from BSPs
- move `usbd-x` crates used only in examples to `[dev-dependencies]`
- removed unnecessary dependency on `nb` (#510)

---

Changelog tracking started at v0.8.0
