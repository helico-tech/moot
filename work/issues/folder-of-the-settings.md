# A folder that everybody can write in lets others replace the settings, and moot does not say so

**Found in** the review of M5.3-11. **Pick up with** M5.5-06, the chart: a ConfigMap is where a simple check goes wrong.

`moot serve` and `moot config` warn when everybody on the machine can write `config.toml`. They do not look at the folder around it. With
`/etc/moot` at 0777 and the file at 0644 anybody can put another file in its place, with a `url` of their own. Then the setup link and the
sign-in links go there, with their token. A host has to open the folder by mistake first: the lines in our pages make it 0755.

**Do:** warn when the folder has the write bit for everybody and no sticky bit: `Everybody on this machine can write in <folder>, which has
the settings of moot. Type: chmod o-w <folder>`, with `for_a_shell`. **But not in a pod.** As far as we know Kubernetes mounts a ConfigMap
as a folder of 0777 that is read-only, so this check alone would warn at each start there, with a command that cannot work. Look at a real
one first, and leave out a folder that is on a read-only file system.

**Test:** `what_the_start_says_of_the_settings` in `cli.rs`: a folder of 0777 has the line, one of 1777 and one of 0755 do not. And in the
test of the chart: a usual start has no warning.
