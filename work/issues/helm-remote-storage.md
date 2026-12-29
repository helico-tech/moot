# Keep remote storage out of the chart until it has deployment tests

The chart runs one server with SQLite and local uploads on a retained volume. The binary also accepts Postgres and experimental remote uploads. Do not copy those settings into Helm values yet.

Before widening the chart schema, mount secret files separately from the ConfigMap, wire workload identity with a narrowly scoped projected token and verify that the service and administrative commands see the same inputs. Test the first start, removal of the opt-in, restart, wrong ownership and changing credentials in disposable clusters. Keep one replica. Docker emulators do not verify hosted identity or renewal.
