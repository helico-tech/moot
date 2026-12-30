# What moot can reuse from Thesys OpenUI

**Yes for local rendering. No ready-made Rust validator found.** Given a string, `@openuidev/react-lang` can render
moot's own components. No model, Thesys Gateway, prebuilt chat UI or tool service is required.
Generating the string is a separate job. The [package list][packages] and [renderer input][input] distinguish these parts.
Local rendering does **not** mean the default install and development build stay offline (below).

Checked 30 December 2026. Both [@openuidev/lang-core][core] and [@openuidev/react-lang][react] were at 1.4.3.
Compared the published npm source maps
with [release source][release] at `6ec7cec` (including parser, library, renderer and state hook). No package was installed or run.

## From text to components

- **Language.** [OpenUI Lang 1.0][spec] is a program, not a JSON tree. For example, `root = Card([title])` can precede
  `title = Text("Ready")` if the library defines both components. Arguments follow prop key order; `null` skips an
  optional argument. Later definitions replace earlier ones. Without `root`, the [parser][entry] tries the first call
  to the library's root component and reports `no-root`. Expressions can also choose the root at runtime.
- **Catalogue.** [Define a component][component] with a name, description, Zod object and React adapter.
  [createLibrary][library] collects these, an optional root, functions and actions. It can produce prompt text,
  a library description (`toSpec`) and a schema (`toJSONSchema`). The [renderer][render] looks up the component by
  name and passes `props` and `renderNode` for children. Moot would write the adapters over its [own primitives][ui]
  and version the prop order: reordering keys changes the meaning of saved text.
- **Streaming.** [createStreamingParser][stream] accepts chunks with `push` or the whole string with `set`. It caches completed statements
  and can close an unfinished one for display. [React][input] takes the accumulated `response`, calls `set(program, !isStreaming)`
  and [evaluates props][eval] for display. `onParseResult` gets the [unevaluated result][raw], not a veto before rendering.
  [Message markers][markers] can separate content, context and end; plain OpenUI works without them. Moot would supply
  transport, decide when input is final and store it. This is not moot's [resumable event stream][events].

## What can happen without an action callback

- The [renderer store][store] keeps `$` bindings and form fields. `initialState` restores values;
  [onStateUpdate][update] reports snapshots. Saving them, deciding whose state it is and synchronising tabs are host work.
- [Action handling][actions] runs `@Set` and `@Reset` locally. `@Run` refreshes a query or runs a mutation.
  [Queries][queries] can start automatically after streaming. The [manager][provider] needs a supplied `toolProvider`
  to call tools. In contrast, `@OpenUrl`, `@ToAssistant` and custom actions deliver events with form data to
  `onAction`; the host decides whether to open, send or act. **Omitting `onAction` does not disable tools.**
- [Restricted action slots][slots] guide the prompt and schema, not runtime enforcement. The [streaming guard][guard]
  on imperative actions is for bundles, not plain language text. Moot would need to disable interaction during previews,
  withhold tools unless deliberately enabled, check URLs and payloads, and enforce rights in [operations][operations].

## Can Rust check the same text without running it?

**Static checks are possible, but schema validation alone is not enough.** The [published packages][packages] list no
Rust parser. The [JavaScript parser][compile] takes `createParser(library.toJSONSchema(), library.root)`. It compiles
component and call definitions into ordered parameters, not a schema for the source string. The exported
[validate][validate] checks one field against rules, not a document. Core also [exports][exports] `tokenize`, `split`,
`parseExpression` and `walkAST` separately from `evaluateRoot`, but those are JavaScript APIs.

[Parsing][result] returns a root or root expression, declarations and diagnostics including incomplete input,
unresolved references, orphans and errors. It [drops or repairs invalid props and components][repair],
[defers dynamic values][defer] and even [evaluates built-in expressions in state defaults][defaults]. A rendered tree
is not proof of acceptance. Neither a static check nor the catalogue predicts future tool results or user state.

For a no-evaluation boundary, moot would need its own strict parser and checker for an explicitly bounded subset
(for example, literal props and nested components only), with matching catalogue versions, size and depth limits,
and shared acceptance and rejection examples. A typed JSON tree would be a different contract, not the same text.

## Dependencies and network access

- [MIT][license]: retain the copyright and permission notice. [Core][core] has no regular dependencies. Both packages
  require Zod `^3.25.0 || ^4.0.0` but [schemas must be v4][zod]. The MCP SDK is optional.
  [react-lang][react] requires React, lists React DOM and React Native as optional peers, and pulls core `^1.4.3`,
  [observability][obs] `^0.0.4` and [devtools][dev] `^0.3.2`. Devtools adds `lucide-react` and peers on React and React DOM.
  [Moot][manifest] already uses React and React DOM 19, not Zod.
- Core's [install telemetry][telemetry] defaults on. Set `OPENUI_TELEMETRY_DISABLED=1` or `DO_NOT_TRACK=1` before
  installation. [Runtime telemetry][runtime] is opt-in on servers, including sampled parser calls, not browsers.
- The [development web entry][bootstrap] auto-mounts devtools, which [imports JavaScript from jsDelivr][cdn].
  That conflicts with [moot's self-only script policy][csp]. The bootstrap is development-only.

**Not checked:** actual bundle size, network traffic under Vite, offline development without the widget,
performance on long messages, or agreement with any independent Rust implementation.

[release]: https://github.com/thesysdev/openui/tree/6ec7cec45f56a176b1941b54ea7e872efa60531f
[packages]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/README.md#packages
[core]: https://registry.npmjs.org/@openuidev/lang-core/1.4.3
[exports]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/index.ts#L30-L80
[react]: https://registry.npmjs.org/@openuidev/react-lang/1.4.3
[dev]: https://registry.npmjs.org/@openuidev/devtools/0.3.2
[obs]: https://registry.npmjs.org/@openuidev/observability/0.0.4
[ui]: ../design/ui.md#4-components
[events]: ../architecture.md#events
[operations]: ../architecture.md#the-one-rule-operations-in-events-out
[manifest]: ../../crates/moot-web/ui/package.json
[csp]: ../../crates/moot-web/src/lib.rs#L23-L28
[spec]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/docs/content/docs/openui-lang/specification/index.mdx#L8-L55
[entry]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/parser/parser.ts#L260-L272
[component]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/react-lang/src/library.ts#L57-L74
[library]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/library.ts#L233-L342
[render]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/react-lang/src/Renderer.tsx#L228-L258
[stream]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/parser/parser.ts#L543-L745
[input]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/react-lang/src/hooks/useOpenUIState.ts#L41-L143
[eval]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/react-lang/src/hooks/useOpenUIState.ts#L467-L490
[raw]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/react-lang/src/Renderer.tsx#L334-L339
[markers]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/docs/content/docs/openui-lang/specification/index.mdx#L127-L146
[store]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/react-lang/src/hooks/useOpenUIState.ts#L145-L193
[update]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/react-lang/src/hooks/useOpenUIState.ts#L257-L268
[actions]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/react-lang/src/hooks/useOpenUIState.ts#L322-L427
[queries]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/react-lang/src/hooks/useOpenUIState.ts#L218-L247
[provider]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/runtime/queryManager.ts#L246-L594
[slots]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/docs/content/docs/openui-lang/specification/index.mdx#L115-L123
[guard]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/react-lang/src/hooks/useOpenUIState.ts#L92-L97
[compile]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/parser/parser.ts#L775-L852
[validate]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/utils/validation.ts#L129-L148
[result]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/parser/parser.ts#L350-L399
[repair]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/parser/materialize.ts#L369-L435
[defer]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/parser/validation.ts#L375-L405
[defaults]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/parser/parser.ts#L99-L125
[license]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/LICENSE#L1-L14
[zod]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/signature.ts#L53-L62
[telemetry]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/docs/content/docs/openui-lang/telemetry.mdx#L49-L75
[runtime]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/lang-core/src/telemetry/runtime.ts#L15-L40
[bootstrap]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/react-lang/src/devtoolsBootstrap.ts#L15-L50
[cdn]: https://github.com/thesysdev/openui/blob/6ec7cec45f56a176b1941b54ea7e872efa60531f/packages/devtools/src/cdn.ts#L22-L74
