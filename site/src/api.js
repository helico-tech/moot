// The public reference comes from the operation table and the demo run, not a second list of calls.
import { fields, fold, list, paragraph as p, code, reference, section as part, escape } from './reference.js';
import { guides } from './guides.js';

export const operations = doc => Object.entries(doc.paths).flatMap(([path, { post }]) => post?.operationId && !post['x-step-of'] ? [{ path, ...post }] : []);
export function sinceVersions([baseline, ...later]) {
  const known = new Map(operations(baseline).map(op => [op.operationId, undefined]));
  for (const doc of later) for (const { operationId } of operations(doc)) {
    if (!known.has(operationId)) known.set(operationId, doc.info.version);
  }
  return known;
}

const tick = text => `\`${text}\``;
const opLink = (name, label = name) => `[${label}](/api/${name})`;
const typeLink = name => `[${name}](/api/types#${name})`;
const typeName = ref => ref.split('/').at(-1);
const io = schema => schema?.content?.['application/json']?.schema;
const json = value => JSON.stringify(value, (key, v) => Array.isArray(v) && v.length > 3 && key !== '' ? [...v.slice(0, 2), `… ${v.length - 2} more`] : v, 2);
const exampleJson = value => code('json', json(value));
const kind = schema => {
  if (schema.$ref) return typeLink(typeName(schema.$ref));
  if (schema.items) return `list of ${kind(schema.items)}`;
  if (schema.oneOf || schema.anyOf) return (schema.oneOf ?? schema.anyOf).map(kind).join(' or ');
  if (schema.allOf) return schema.allOf.map(kind).join(' and ');
  return (Array.isArray(schema.type) ? schema.type : [schema.type]).filter(Boolean).join(' or ') || 'any value';
};
function notes(schema) {
  const limits = Object.entries({ minimum: 'At least', maximum: 'At most', minLength: 'Fewest characters:', maxLength: 'Most characters:', minItems: 'Fewest items:', maxItems: 'Most items:' });
  return [schema.description,
    Object.hasOwn(schema, 'const') && `Always ${tick(JSON.stringify(schema.const))}.`,
    schema.enum && `Values: ${schema.enum.map(v => tick(JSON.stringify(v))).join(', ')}.`,
    schema['x-values'] && `Current values: ${schema['x-values'].map(tick).join(', ')}.`,
    Object.hasOwn(schema, 'default') && `Default: ${tick(JSON.stringify(schema.default))}.`,
    ...limits.filter(([key]) => Object.hasOwn(schema, key)).map(([key, label]) => `${label} ${schema[key]}.`),
  ].filter(Boolean).map((text, i, all) => i < all.length - 1 && !/[.!?:]$/.test(text) ? `${text}.` : text).join(' ');
}
function schemaBlocks(schema, shapes, expand = false) {
  const name = schema.$ref && typeName(schema.$ref);
  if (expand && name) schema = shapes[name];
  return [
    name && expand && p(`Type: ${typeLink(name)}.`),
    notes(schema) && p(notes(schema)),
    schema.properties ? fields(Object.entries(schema.properties).map(([field, value]) => [tick(field),
      `${kind(value)}${schema.required?.includes(field) ? '' : ' · optional'}${notes(value) ? ` — ${notes(value)}` : ''}`,
    ])) : p(schema.type === 'object' && schema.additionalProperties === false ? 'An empty object.' : `Type: ${kind(schema)}.`),
  ].filter(Boolean);
}

const roles = { anyone: 'Anyone, without signing in', account: 'Anyone with an account on this server', server_admin: 'Server admins', member: 'Workspace members', admin: 'Workspace owners and admins' };
const rights = { read: 'Read', write: 'Write', manage: 'Manage', passkey: 'Manage, with approval by passkey', browser: 'Manage, with a person in the browser' };
const asks = {
  sure: 'When asked to confirm, read `about` in the error. Send the call again with `sure` set to `true` only if you mean to go ahead.',
  passkey: 'On `needs_person`, open `open_url` in the browser and approve with a passkey. Then send the same call with the `question` from the error.',
  browser: 'On `needs_person`, open `open_url` to finish in the browser. If the error includes `question`, send it with the same call after approval.',
};
const repeats = { same: 'Nothing changes again.', refused: 'It is refused because it is already done.', another: 'It can do it again.' };
const every = ms => ({ 1000: 'second', 60000: 'minute', 3600000: 'hour' })[ms] ?? (ms % 60000 ? `${ms / 1000} seconds` : `${ms / 60000} minutes`);
const limit = l => `${l.size} at once per ${l.per}, then ${l.every_ms < 1000 ? `${1000 / l.every_ms} more every second` : `one more every ${every(l.every_ms)}`}.`;

function operationPage(op, recorded, base, version, since, shapes, byName) {
  const { operationId: name, path, summary, description, responses, requestBody, 'x-moot': row } = op;
  const workspace = path.startsWith('/{workspace}');
  const error = key => `[${key}](/api/errors#${key})`;
  const sections = [
    part('Call', p(`\`POST ${path}\``), ...(description ? [p(description)] : []), fields([
      ['Who may call', roles[row.who]],
      ['Token', row.who === 'anyone' ? 'Not needed.' : `${workspace ? 'Workspace' : 'Server'} token · ${rights[row.right]}. [Choose a token](/api/sign-in).`],
      ['Call again', repeats[row.again]],
      ...(row.limit ? [['Limit', limit(row.limit) + (row.limit.on_top ? ` Also: ${limit(row.limit.on_top)}` : '')]] : []),
      ...(since ? [['Since', since]] : []),
    ]), ...(row.asks ? [p(asks[row.asks])] : [])),
    part('Input', ...schemaBlocks(io(requestBody), shapes, true)),
    part('Output', ...schemaBlocks(io(responses['200']), shapes, true)),
  ];
  if (recorded.examples.length) sections.splice(1, 0, part('Examples', ...recorded.examples.map((sample, i) => {
    const call = byName.get(sample.operation);
    const address = new URL(call.path.replace('{workspace}', 'stroopwafel'), base).href;
    const auth = call['x-moot'].who === 'anyone' ? [] : ['  -H "Authorization: Bearer $MOOT_TOKEN"'];
    const body = JSON.stringify(sample.input).replaceAll("'", "'\\''");
    const examples = [
      ...(sample.operation === name ? [] : [p(`Follow-up: ${opLink(sample.operation)}.`)]),
      p('Command line'), code('sh', sample.command),
      p('HTTP'), code('sh', [`curl ${address}`, ...auth, '  -H "Content-Type: application/json"', `  -d '${body}'`].join(' \\\n')),
      p(`MCP tool: ${tick(call['x-moot'].tool)}`), exampleJson(sample.input),
      ...(sample.asks ? [p('What it asks first'), exampleJson({ error: sample.asks })] : []),
      ...(Object.hasOwn(sample, 'output') ? [p('Answer from the demo'), exampleJson(sample.output)] : [p('No final answer was recorded in the demo.')]),
    ];
    const types = [...new Set(Object.values(sample.events ?? {}).flat().map(event => event.type))];
    if (types.length) examples.push(p(`Events written: ${types.map(type => `[${type}](/api/events#${type})`).join(', ')}.`));
    return i ? fold(`Example ${i + 1}`, examples) : { html: examples.map(b => b.html).join(''), md: examples.map(b => b.md).join('\n\n') };
  })));
  sections.push(part('Errors', p(row.errors.map(error).join(', ')), ...recorded.errors.map(sample =>
    fold(sample.error.code, [code('sh', sample.command), p(sample.error.message), exampleJson({ error: sample.error })]),
  )));
  return reference(`api/${name}`, name, summary, sections, { version });
}

export function apiReference(doc, examples, history) {
  const ops = operations(doc), shapes = doc.components.schemas, since = sinceVersions(history), version = doc.info.version;
  const options = { version }, byName = new Map(ops.map(op => [op.operationId, op]));
  const pages = {}, groups = new Map(), index = {}, samples = new Map();
  const eventTypes = shapes.Event.discriminator.mapping;
  for (const op of ops) {
    const { operationId: name } = op, recorded = examples.operations[name];
    if (!recorded || [...recorded.examples, ...recorded.errors].some(sample => !byName.has(sample.operation))) throw new Error(`Missing or wrong examples for ${name}`);
    pages[`api/${name}`] = operationPage(op, recorded, examples.url, version, since.get(name), shapes, byName);
    const group = op.tags[0], items = groups.get(group) ?? [];
    items.push(op); groups.set(group, items);
    for (const sample of recorded.examples) for (const event of Object.values(sample.events ?? {}).flat()) {
      if (!Object.hasOwn(eventTypes, event.type)) throw new Error(`Unknown event: ${event.type}`);
      if (!samples.has(event.type)) samples.set(event.type, event);
    }
    const schema = spec => shapes[typeName(io(spec).$ref)] ?? io(spec);
    index[name] = [op.description, ...[op.requestBody, op.responses['200']].flatMap(spec => Object.keys(schema(spec).properties ?? {}))].join(' ');
  }
  const intro = part('Start here', list([
    '[Get started](/start) · [Sign in and choose a token](/api/sign-in) · [Command line](/cli)',
    '[Follow what happens](/api/stream) · [Files](/api/files) · [Bots](/bots) · [Agents and MCP](/agents) · [Webhooks](/webhooks)',
    '[Events](/api/events) · [Errors](/api/errors) · [Types](/api/types) · [OpenAPI document](/api/openapi.json) · [List for agents](/llms.txt)',
  ]));
  const search = { md: '', html: `<div class="js api-search" data-api-search><label for="find-operation">Find an operation</label><input id="find-operation" type="search" placeholder="Name, help or field" autocomplete="off" aria-controls="operation-list"><p role="status" class="small"></p></div>` };
  const groupTitle = name => ({ dm: 'Direct messages', auth: 'Sessions' })[name] ?? name[0].toUpperCase() + name.slice(1);
  const sorted = [...groups].sort(([a], [b]) => a.localeCompare(b));
  const groupList = {
    md: sorted.map(([group, items]) => `### ${groupTitle(group)}\n\n${items.map(op => `- ${opLink(op.operationId)} — ${op.summary}`).join('\n')}`).join('\n\n'),
    html: `<div id="operation-list">${sorted.map(([group, items]) => `<div data-api-group><h3>${escape(groupTitle(group))}</h3><ul>${items.map(op => `<li data-operation="${op.operationId}"><a href="/api/${op.operationId}">${op.operationId}</a><span>${escape(op.summary)}</span></li>`).join('')}</ul></div>`).join('')}</div>`,
  };
  pages.api = reference('api', 'API', 'The web app, the command line, HTTP and MCP all do the same things.', [
    intro,
    part('One list of actions', p('Every action comes from one table. See the same call over HTTP, the command line and MCP in the [message.send example](/api/message.send#examples). Your server has the OpenAPI document for its own version at `/api/v1/openapi.json`.')),
    part('Operations', search, groupList),
  ], { ...options, parent: false });
  pages['api/events'] = reference('api/events', 'Events', 'What happens in a workspace.', [
    part('Read events', p('See [how to follow the stream](/api/stream). Each frame has `type`, `data` and `at` (Unix milliseconds in UTC). A stored event has `seq`. Keep the `seq` of a `ping` too. Skip types you do not know.')),
    ...Object.entries(eventTypes).map(([type, ref]) => {
      const shape = shapes[typeName(ref)];
      return [type, [p(shape.description), ...schemaBlocks(shape.properties.data, shapes), ...(samples.has(type) ? [fold('Example from the demo', [exampleJson(samples.get(type))])] : [])], type];
    }),
  ], options);
  pages['api/errors'] = reference('api/errors', 'Errors', 'Read the code in the reply and show the message to a person.', [
    part('Read the reply', p(`Errors can be added. If a code is new to your program, use the HTTP status. See ${typeLink('ErrorBody')} for the reply.`), p('Give the request number (`x-request-id`) to whoever runs the server if you need help.')),
    ...doc['x-errors'].map(({ code: name, status, exit, is_for_now, meaning }) => [name, [p(meaning), p(`HTTP ${status} · CLI exit ${exit} · ${is_for_now ? 'Try again later' : 'Do not retry unchanged'}.`)], name]),
  ], options);
  pages['api/types'] = reference('api/types', 'Types', 'Fields and values in calls and replies.', [[null,
    Object.entries(shapes).sort(([a], [b]) => a.localeCompare(b)).map(([name, schema]) => fold(name, schemaBlocks(schema, shapes), name)),
  ]], options);
  Object.assign(pages, guides(doc, options));
  return { pages, index };
}
