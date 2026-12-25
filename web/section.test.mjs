import assert from "node:assert/strict";
import { test } from "node:test";
import { Section, spacedAges, spacedReleases, weights } from "./section.js";

const DAY = 86400;
const bed = (time, subject = "") => ({ id: "x", time, subject });

function section() {
  return new Section({
    name: "x",
    parts: ["docs", "src"],
    beds: [bed(1.55e9), bed(1.56e9), bed(1.59e9)],
    ages: [
      { name: "2019", short: "2019", first: 0 },
      { name: "2020", short: "2020", first: 2 },
    ],
    changes: [
      [0, 0, 100, 0, 1, 200],
      [0, 1, -20, 1, 1, 50],
      [0, 0, -100, 1, 1, -10, 2, 1, 5],
    ],
    releases: [],
    finds: [
      { bed: 0, part: 1, path: "a", line: 1, text: "short" },
      { bed: 1, part: 1, path: "a", line: 2, text: "a longer line" },
      { bed: 2, part: 1, path: "a", line: 3, text: "newest" },
    ],
  });
}

test("moving back and forth in time lands on the same lines", () => {
  const s = section();
  assert.deepEqual([...s.lines], [0, 180, 0, 40, 0, 5]);
  s.goTo(1);
  assert.deepEqual([...s.lines], [100, 200, 0, 0, 0, 0]);
  s.goTo(0);
  assert.ok(s.lines.every((n) => n === 0));
  s.goTo(99);
  assert.equal(s.at, 3);
  assert.deepEqual([...s.lines], [0, 180, 0, 40, 0, 5]);
});

test("totals, laid, and worn add up", () => {
  const s = section();
  assert.deepEqual([...s.totals], [0, 300, 330, 225]);
  assert.deepEqual([...s.laid], [300, 50, 5]);
  assert.deepEqual([...s.worn], [0, 20, 110]);
  assert.equal(s.left(1), 40);
});

test("only a commit that strips a tenth of the ground is an unconformity", () => {
  assert.deepEqual(section().unconformities(), [{ bed: 2, share: 1 / 3, worn: 110 }]);
});

test("the scale allows for ground that was higher before", () => {
  const s = section();
  assert.deepEqual(
    s.peaks((n) => n),
    [100, 230],
  );
  assert.equal(s.at, 3);
});

test("ages are newest first and count what is left", () => {
  assert.deepEqual(section().ages(), [
    { name: "2020", short: "2020", first: 2, last: 2, laid: 5, left: 5 },
    { name: "2019", short: "2019", first: 0, last: 1, laid: 350, left: 220 },
  ]);
  assert.deepEqual([...section().ageOf], [0, 0, 1]);
});

test("one fossil per age and part", () => {
  assert.deepEqual(
    section()
      .fossils()
      .map((f) => f.text),
    ["a longer line", "newest"],
  );
});

test("weights match the terminal drawing's", () => {
  assert.deepEqual(weights(0, 4), [0, 1, 0, 0]);
  assert.deepEqual(weights(1, 4), [3, 1, 3, 0]);
  assert.deepEqual(weights(0.25, 4), [0, 0.5, 1, 0.5]);
  assert.deepEqual(weights(0.7, 1), [0, 1, 0, 0]);
});

test("the span is said in the largest unit that fits", () => {
  const span = (days) => {
    const s = section();
    s.beds = [bed(0), bed(days * DAY)];
    return s.span();
  };
  assert.equal(span(3500), "9 years");
  assert.equal(span(400), "13 months");
  assert.equal(span(12), "12 days");
  assert.equal(span(0), "1 day");
});

test("the busier of two crowded ages is labeled", () => {
  const ages = [
    { short: "2026", first: 12, last: 40 },
    { short: "2025", first: 10, last: 11 },
    { short: "2024", first: 0, last: 9 },
  ];
  assert.deepEqual(
    spacedAges(ages, (bed) => bed * 10, 38).map((a) => a.short),
    ["2026", "2024"],
  );
});

test("whole versions win a crowded margin", () => {
  const releases = [
    [1, "0.9.0"],
    [2, "1.0.0"],
    [3, "1.0.1"],
    [9, "1.1.0"],
  ];
  const kept = spacedReleases(releases, (b) => b * 5, 12).map((r) => r.version);
  assert.deepEqual(kept, ["1.0.0", "1.1.0"]);
  assert.deepEqual(
    spacedReleases(releases, (b) => (b < 9 ? null : 1), 12).map((r) => r.version),
    ["1.1.0"],
  );
});
