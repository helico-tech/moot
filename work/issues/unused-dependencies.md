# Let Cargo warn about unused libraries again

**Found in** M0-01. **Pick up with** M5-07.

Each crate lists all its libraries from the first day (ADR 0001), before the code that uses them. Cargo 1.100 warns about
each one that is not used yet, about ten lines in every build. So the root `Cargo.toml` has `unused_dependencies = "allow"`.

**Do:** When the last of them is used (`hmac`, for outgoing webhooks), delete
`[workspace.lints.cargo]` and the comment above it. Then
remove from the crates whatever Cargo still names.
