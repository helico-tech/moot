import assert from 'node:assert/strict';
import { test } from 'node:test';
import { sinceVersions } from './api.js';

const doc = (version, ...names) => ({
  info: { version },
  paths: Object.fromEntries(names.map(operationId => [`/api/v1/${operationId}`, { post: { operationId } }])),
});

test('operations in the baseline have no badge; new ones keep their first version', () => {
  const first = doc('0.11.0', 'message.send');
  const later = doc('1.1.0', 'message.send', 'message.pin');
  assert.deepEqual([...sinceVersions([first, later])], [['message.send', undefined], ['message.pin', '1.1.0']]);
});
