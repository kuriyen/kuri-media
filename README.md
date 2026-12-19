# kuri-media — picture and sound, straight from one device to another

Video calls, cloud gaming and remote desktop, camera streams, and playing a
home's video on any screen. Cloud gaming and remote desktop are one component:
a machine's screen, sound and input, carried to another device.

Picture and sound go directly between the two devices. Finding each other and
getting through firewalls is [Kuri Link](https://github.com/kuriyen/kuri-link)'s
job; when no direct path opens, a relay passes the encrypted packets on without
being able to read them.

Calls use royalty-free codecs by default. Low-latency streaming uses the
hardware encoders the operating system and the GPU provide; this repository
carries no codec of its own.

kuri-media is part of [Kuriyen](https://github.com/kuriyen).

> **Status:** nothing is here yet. Each part will have its service in
> `server/` and its Flutter package in `app/`.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT), at your option. Unless you explicitly state
otherwise, any contribution intentionally submitted for inclusion in this work,
as defined in the Apache-2.0 license, shall be dual licensed as above, without
any additional terms or conditions.
