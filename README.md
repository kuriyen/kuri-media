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

> **Status:** the rules of calls are here. What carries picture and sound is
> not yet.

## What is here

| | |
|---|---|
| [`crates/kuri-media-calls`](crates/kuri-media-calls) | The rules of calls: who rings whom, who answers, who is in a call and what each device in it shows. It carries no picture and no sound, and passes on unread what two devices must tell each other to reach one another. Any host can have it: one says who may be in a call with whom, and what a call may be about. |

A call is only in memory. A device in one says every quarter of a minute that
it is still there, and is taken out when it has not for three; so a phone that
lost its network does not keep a call open. The host is told of every device
that is in it no longer, however it went. A call is over once nobody else is
in it or being rung, but for one that was started to stay, as a meeting is.

## Build and test

```sh
cargo test --workspace
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT), at your option. Unless you explicitly state
otherwise, any contribution intentionally submitted for inclusion in this work,
as defined in the Apache-2.0 license, shall be dual licensed as above, without
any additional terms or conditions.
