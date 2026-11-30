# ATSAMD09D

A peripheral access crate for the ATSAMD09D chip from Microchip (née Atmel) for Rust Embedded projects.

## [Documentation](https://docs.rs/atsamd09d)

This source is generated at build time using `svd2rust` (see `atsamd-hal-pac-builder`).

Microchip does not ship a SAMD09 SVD here; `svd/devices/atsamd09d.yml` derives one from the ATSAMD11D14AU
SVD by removing the peripherals the SAMD09 lacks (USB, TCC0, SERCOM2, DAC, AC). It was checked register by
register against Microchip's ATSAMD09D14A.atdf (SAMD09 DFP 1.1.76).

## License

Licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/atsamd-rs/atsamd/blob/master/LICENSE-APACHE) or
  http://www.apache.org/licenses/LICENSE-2.0)
- MIT license ([LICENSE-MIT](https://github.com/atsamd-rs/atsamd/blob/master/LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.
