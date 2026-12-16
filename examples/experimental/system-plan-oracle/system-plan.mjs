/**
 * Experimental CPU-only scheduling oracle, not a NuLang runtime or executor.
 * IDs and resource keys are canonical ASCII strings. Lexicographic order is
 * the explicit tie-break for independent ready systems. A batch is only a
 * declaration-level compatibility assertion, not a proof of parallel safety.
 */
const MAX_SYSTEMS = 1024;
const MAX_REFERENCES = 4096;
const validKey = (value) => typeof value === 'string' && /^[A-Za-z0-9_.:-]{1,128}$/.test(value);
const intersects = (a, b) => [...a].some(key => b.has(key));

export function planSystems(systems) {
  if (!Array.isArray(systems)) throw new TypeError('invalid systems');
  if (systems.length > MAX_SYSTEMS) throw new RangeError('system budget exceeded');
  let references = 0;
  const keys = (value) => {
    if (!Array.isArray(value)) throw new TypeError('invalid access/dependency declarations');
    references += value.length;
    if (references > MAX_REFERENCES) throw new RangeError('reference budget exceeded');
    for (const key of value) if (!validKey(key)) throw new TypeError('invalid declaration key');
    return new Set(value);
  };
  const byId = new Map();
  for (const system of systems) {
    if (!system || !validKey(system.id)) throw new TypeError('invalid system id');
    if (byId.has(system.id)) throw new Error('duplicate system id');
    byId.set(system.id, {reads: keys(system.reads), writes: keys(system.writes), after: keys(system.after)});
  }
  for (const {after} of byId.values()) {
    for (const dependency of after) if (!byId.has(dependency)) throw new Error('unknown dependency');
  }
  const remaining = new Set([...byId.keys()].sort());
  const completed = new Set();
  const batches = [];
  while (remaining.size) {
    const batch = [];
    const reads = new Set(), writes = new Set();
    for (const id of remaining) {
      const system = byId.get(id);
      if ([...system.after].some(dependency => !completed.has(dependency))) continue;
      if (intersects(system.writes, reads) || intersects(system.writes, writes) || intersects(system.reads, writes)) continue;
      batch.push(id);
      for (const key of system.reads) reads.add(key);
      for (const key of system.writes) writes.add(key);
    }
    if (!batch.length) throw new Error('dependency cycle');
    for (const id of batch) { remaining.delete(id); completed.add(id); }
    batches.push(Object.freeze(batch));
  }
  return Object.freeze(batches);
}
