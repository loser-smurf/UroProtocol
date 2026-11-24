# INSECURE test keys — tests only

The withdraw circuit's proving and verification keys from a **fixed public seed**
(`withdraw::INSECURE_SETUP_SEED`). Anyone can rebuild them and forge proofs. They exist only so
that the Rust tests can check the circuit and that keys of different setups reject each other's
proofs. Never deploy a pool with them.

`npm run gen:insecure-keys` rebuilds this folder; CI checks that the result equals what is
committed.
