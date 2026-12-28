# A test push

**Found in** [the plan of the log](../logging.md#8-what-moot-does-not-build). **Pick up when** somebody wants to know if pushes reach them.

Whoever turns notifications on hears nothing until the next message that is for them. When none comes, they cannot tell whether nobody wrote or
the push got lost. From 0.8.0 on the one who runs moot sees that pushes fail, and the person themselves does not.

**Do:** an operation that sends one push to one's own browsers and answers what came of it for each, and a button for it in the settings of notifications.

**Test:** a push service in the test that takes it, one that refuses it and one that is silent: the answer says which.
