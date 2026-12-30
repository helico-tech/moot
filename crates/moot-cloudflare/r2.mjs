// Only the workspace owner supplies the identity, stored name and checked byte interval.
function prefixOf({ id, stamp }) {
  if (!Number.isSafeInteger(id) || id <= 0 || typeof stamp !== 'string' || !/^[\w-]{43}$/.test(stamp)) {
    throw new Error('unavailable');
  }
  return `workspaces/${id}/${stamp}/`;
}

// A check counts completed objects, not file references. Never retain a list of names.
export async function uploadSizes(workspaces, list) {
  const sizes = [];
  let pages = 40;
  for (const workspace of workspaces) {
    const prefix = prefixOf(workspace);
    let cursor, previous, bytes = 0;
    for (;;) {
      if (pages === 0) throw Error('unavailable');
      pages--;
      const page = await list({ prefix, limit: 500, cursor });
      if (typeof page?.truncated !== 'boolean' || !Array.isArray(page.objects) || page.objects.length > 500
        || page.delimitedPrefixes?.length) throw Error('unavailable');
      // R2 lists keys lexicographically. Require strict progress, including across pages.
      for (const { key, size } of page.objects) {
        if (typeof key !== 'string' || !key.startsWith(prefix) || (previous !== undefined && key <= previous)
          || !Number.isSafeInteger(size) || size < 0) throw Error('unavailable');
        bytes += size;
        if (!Number.isSafeInteger(bytes)) throw Error('unavailable');
        previous = key;
      }
      if (!page.truncated) break;
      if (!page.objects.length || typeof page.cursor !== 'string' || !page.cursor || page.cursor === cursor) {
        throw Error('unavailable');
      }
      cursor = page.cursor;
    }
    sizes.push(bytes);
  }
  return sizes;
}

// A timer started under one blockConcurrencyWhile cannot unblock a different turn.
// Share an absolute deadline, but race each read inside the gate (or outside for R2).
export function checkReads(budget = 5000) {
  const clock = Date.now;
  let end, last;
  const remaining = () => {
    const now = clock();
    if (!Number.isSafeInteger(now) || now < 0 || (last != null && now < last)) return 0;
    end ??= now + budget;
    last = now;
    return end - now;
  };
  return async work => {
    const left = remaining();
    if (left <= 0) return null;
    let timer;
    try {
      const deadline = new Promise(resolve => { timer = setTimeout(() => resolve(null), left); });
      const value = await Promise.race([work(), deadline]);
      return remaining() > 0 ? value : null;
    } finally { clearTimeout(timer); }
  };
}
