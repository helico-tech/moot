// Before every unit test: Node has no page, and what is asked for goes to the workspace of the page.
Object.assign(globalThis, { location: { origin: "https://chat.example.com", pathname: "/test" } });
