# ATSAMD09D

A peripheral access crate for the ATSAMD09D chip from Microchip (née Atmel) for Rust Embedded projects.

## [Documentation](https://docs.rs/atsamd09d)

This source is generated at build time using `svd2rust` (see `atsamd-hal-pac-builder`).

The SVD, `svd/ATSAMD09D14A.svd`, is Microchip's own, from the SAMD09 device family pack (SAMD09_DFP 2.6.271).
`svd/devices/atsamd09d.yml` adds the DMAC trigger enumeration and the PTC interrupt (18), which the SVD
omits; both are taken from the pack's ATSAMD09D14A.atdf.

## License

Licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/atsamd-rs/atsamd/blob/master/LICENSE-APACHE) or
  http://www.apache.org/licenses/LICENSE-2.0)
- MIT license ([LICENSE-MIT](https://github.com/atsamd-rs/atsamd/blob/master/LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.
