import { test } from 'node:test';
import assert from 'node:assert/strict';
import { planSystems } from './system-plan.mjs';
const s = (id, reads = [], writes = [], after = []) => ({id, reads, writes, after});
test('empty world has no batches', () => assert.deepEqual(planSystems([]), []));
test('read-only systems share a batch; writer is isolated', () => {
  assert.deepEqual(planSystems([s('c',[],['p']),s('b',['p']),s('a',['p'])]), [['a','b'],['c']]);
});
test('disjoint writers share a batch', () => assert.deepEqual(planSystems([s('b',[],['v']),s('a',[],['p'])]), [['a','b']]));
test('explicit order overrides lexicographic preference', () => assert.deepEqual(planSystems([s('a',[],[],['z']),s('z')]), [['z'],['a']]));
test('duplicate ids rejected', () => assert.throws(() => planSystems([s('a'),s('a')]), /duplicate/));
test('unknown dependencies rejected', () => assert.throws(() => planSystems([s('a',[],[],['b'])]), /unknown/));
test('cycles rejected, even with unrelated runnable systems', () => assert.throws(() => planSystems([s('a',[],[],['b']),s('b',[],[],['a']),s('c')]), /cycle/));
test('stable under reordered declarations', () => {
  const systems=[s('c',['v']),s('b',[],['p']),s('a',['p'],['v'])];
  assert.deepEqual(planSystems(systems),planSystems([...systems].reverse()));
});
test('self dependency rejected', () => assert.throws(() => planSystems([s('a',[],[],['a'])]), /cycle/));
test('invalid identifiers and access declarations rejected', () => {
  assert.throws(() => planSystems([s('')]), /invalid/);
  assert.throws(() => planSystems([s('a','position')]), /invalid/);
  assert.throws(() => planSystems([s('a',[null])]), /invalid/);
});
test('input remains unchanged and returned plan is immutable', () => {
  const input = Object.freeze([Object.freeze(s('a', Object.freeze(['p'])))]);
  const result = planSystems(input);
  assert.deepEqual(result,[['a']]);
  assert.throws(() => result[0].push('b'), TypeError);
});
test('synthetic conflict cases preserve dependency order and batch safety', () => {
  let state = 37;
  const next = () => (state = (Math.imul(state,1664525)+1013904223)>>>0);
  for (let trial=0;trial<100;trial++) {
    const systems=Array.from({length:12},(_,i)=>s(`s${String(i).padStart(2,'0')}`, [`r${next()%5}`], [`r${next()%7}`], i&&next()%3===0 ? [`s${String(next()%i).padStart(2,'0')}`] : []));
    const result=planSystems(systems);
    assert.deepEqual(result,planSystems([...systems].reverse()));
    const byId=new Map(systems.map(x=>[x.id,x]));
    const positions=new Map(result.flatMap((batch,i)=>batch.map(id=>[id,i])));
    assert.equal(positions.size,systems.length);
    assert.equal(result.flat().length,systems.length);
    for(const sys of systems) for(const dep of sys.after) assert.ok(positions.get(dep)<positions.get(sys.id));
    for(const batch of result) for(let i=0;i<batch.length;i++) for(let j=i+1;j<batch.length;j++) {
      const a=byId.get(batch[i]), b=byId.get(batch[j]);
      assert.ok(!a.writes.some(r=>b.reads.includes(r)||b.writes.includes(r)));
      assert.ok(!b.writes.some(r=>a.reads.includes(r)||a.writes.includes(r)));
    }
  }
});
test('bounded admission rejects excess systems or declarations', () => {
  assert.throws(() => planSystems(Array.from({length:1025},(_,i)=>s(`s${i}`))), /budget/);
  assert.throws(() => planSystems([s('a',Array.from({length:4097},(_,i)=>`r${i}`))]), /budget/);
  assert.throws(() => planSystems([s('a'.repeat(129))]), /invalid/);
});
