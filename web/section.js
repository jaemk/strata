// The model behind the drawing: how much of every bed is left in every part
// of the repo after any number of commits. No drawing and no DOM in here.

const DAY = 86400;

/** Where the flat middle of a part ends. Must match FLAT in src/section.rs. */
const FLAT = 0.4;

/** The two parts that count at `x` (0 to 1) and how much: [a, wa, b, wb]. */
export function weights(x, parts) {
  const at = x * parts - 0.5;
  if (at <= 0 || parts < 2) return [0, 1, 0, 0];
  const left = Math.min(Math.floor(at), parts - 1);
  if (left === parts - 1) return [left, 1, left, 0];
  let t = (at - left - FLAT / 2) / (1 - FLAT);
  t = Math.min(1, Math.max(0, t));
  t = t * t * (3 - 2 * t);
  return [left, 1 - t, left + 1, t];
}

export class Section {
  constructor(data) {
    this.data = data;
    this.beds = data.beds;
    this.parts = data.parts.length;
    /** Lines of bed b left in part p, at [b * parts + p], after `at` commits. */
    this.lines = new Int32Array(this.beds.length * this.parts);
    this.at = 0;

    /** The age of each bed, counted from the oldest. */
    this.ageOf = new Uint32Array(this.beds.length);
    data.ages.forEach((age, i) => this.ageOf.fill(i, age.first));
    /** What each bed held when it was laid. */
    this.laid = new Int32Array(this.beds.length);
    /** Lines in the repo after each commit, starting from none. */
    this.totals = new Int32Array(this.beds.length + 1);
    /** What each commit wore away from the beds before it. */
    this.worn = new Int32Array(this.beds.length);
    data.changes.forEach((changes, i) => {
      let total = this.totals[i];
      for (let c = 0; c < changes.length; c += 3) {
        const [bed, , n] = [changes[c], changes[c + 1], changes[c + 2]];
        total += n;
        if (bed === i) this.laid[i] += n;
      }
      this.totals[i + 1] = total;
      this.worn[i] = Math.max(0, this.totals[i] + this.laid[i] - total);
    });
    this.goTo(this.beds.length);
  }

  /** Moves to the state after the first `at` commits, in either direction. */
  goTo(at) {
    at = Math.min(this.beds.length, Math.max(0, Math.round(at)));
    while (this.at < at) this.#apply(this.at++, 1);
    while (this.at > at) this.#apply(--this.at, -1);
  }

  #apply(commit, sign) {
    const changes = this.data.changes[commit];
    for (let c = 0; c < changes.length; c += 3) {
      this.lines[changes[c] * this.parts + changes[c + 1]] += sign * changes[c + 2];
    }
  }

  /** Lines of a bed that are left, in all parts together. */
  left(bed) {
    let sum = 0;
    for (let p = 0; p < this.parts; p++) sum += this.lines[bed * this.parts + p];
    return sum;
  }

  /** The highest each part ever stacks up, for a scale that can stay put. */
  peaks(scale) {
    const was = this.at;
    const peaks = new Array(this.parts).fill(0);
    // The ground can have been higher before a big cleanup, so look at a few
    // points along the way, not only at the end.
    const steps = 24;
    for (let s = 1; s <= steps; s++) {
      this.goTo((this.beds.length * s) / steps);
      for (let p = 0; p < this.parts; p++) {
        let sum = 0;
        for (let b = 0; b < this.at; b++) sum += scale(this.lines[b * this.parts + p]);
        peaks[p] = Math.max(peaks[p], sum);
      }
    }
    this.goTo(was);
    return peaks;
  }

  /**
   * Commits that wore away a large share of everything below them. The line
   * where their bed meets the older ones is an unconformity.
   */
  unconformities() {
    const found = [];
    for (let i = 1; i < this.beds.length; i++) {
      const share = this.worn[i] / Math.max(1, this.totals[i]);
      if (share >= 0.1 && this.worn[i] >= 50) found.push({ bed: i, share, worn: this.worn[i] });
    }
    return found.sort((a, b) => b.share - a.share).slice(0, 6);
  }

  /** The most telling surviving line per age and part, oldest first. */
  fossils() {
    const best = new Map();
    for (const find of this.data.finds) {
      const key = `${this.ageOf[find.bed]}/${find.part}`;
      const kept = best.get(key);
      const score = Math.min(find.text.length, 60);
      if (!kept || score > kept.score) best.set(key, { ...find, score });
    }
    return [...best.values()].sort((a, b) => a.bed - b.bed);
  }

  /** The ages, newest first, with the lines each was laid with and has left. */
  ages() {
    const { ages } = this.data;
    return ages
      .map((age, i) => {
        const last = (ages[i + 1]?.first ?? this.beds.length) - 1;
        let [laid, left] = [0, 0];
        for (let bed = age.first; bed <= last; bed++) {
          left += this.left(bed);
          if (bed < this.at) laid += this.laid[bed];
        }
        return { ...age, last, laid, left };
      })
      .reverse();
  }

  /** How long the history is, in words. */
  span() {
    const days = (this.beds[this.beds.length - 1].time - this.beds[0].time) / DAY;
    if (days >= 730) return `${Math.floor(days / 365.25)} years`;
    if (days >= 60) return `${Math.round(days / 30.4)} months`;
    const whole = Math.max(1, Math.round(days));
    return whole === 1 ? "1 day" : `${whole} days`;
  }
}

/**
 * Picks the ages to label along the timeline, `gap` apart. Of two that are
 * too close, the one with more beds is labeled.
 */
export function spacedAges(ages, x, gap) {
  const kept = [];
  const byBeds = ages
    .map((age) => ({ short: age.short, beds: age.last - age.first + 1, x: x(age.first) }))
    .sort((a, b) => b.beds - a.beds);
  for (const age of byBeds) {
    if (kept.every((k) => Math.abs(k.x - age.x) >= gap)) kept.push(age);
  }
  return kept;
}

/**
 * Picks the releases to label where they fit: whole versions before minor
 * ones before patches, keeping `gap` between labels. `y(bed)` places them.
 */
export function spacedReleases(releases, y, gap) {
  const rank = (v) => {
    const [, minor = 0, patch = 0] = v.split(".").map(Number);
    return patch ? 2 : minor ? 1 : 0;
  };
  const kept = [];
  const byRank = releases
    .map(([bed, version]) => ({ bed, version, rank: rank(version), y: y(bed) }))
    .filter((r) => r.y !== null)
    .sort((a, b) => a.rank - b.rank || b.bed - a.bed);
  for (const r of byRank) {
    if (kept.every((k) => Math.abs(k.y - r.y) >= gap)) kept.push(r);
  }
  return kept;
}
