<script lang="ts">
  // How fit and how tired the rider is, and what they have ridden, over the years.
  import Bars from './Bars.svelte'
  import { fitness } from './bridge'
  import {
    BANDS,
    bandOf,
    dayAt,
    dayName,
    dayNumber,
    daysOf,
    heartOf,
    MEASURES,
    marksOf,
    periodsOf,
    runningTotal,
    standings,
    total,
    totalAt,
    whole,
    within,
    yearOf,
    type Measure,
    type Span,
  } from './fitness'
  import { count } from './format'
  import { scaleBetween } from './graph'
  import Lines, { type Line } from './Lines.svelte'
  import type { Fitness } from './types'

  interface Props {
    /** How many rides and routes have come from other computers: all is read again when it changes. */
    arrived?: number
  }
  let { arrived = 0 }: Props = $props()

  const COLOUR = {
    fitness: '#3b93dd',
    fatigue: '#d55181',
    form: '#f4f7f8',
    outdoor: '#1fa38a',
    indoor: '#9085e9',
    highest: '#ee5a4a',
    average: '#3b93dd',
    this: '#ffd200',
    others: '#7f97a3',
  }

  let all = $state.raw<Fitness | null>(null)
  let percent = $state<number | null>(null)
  let err = $state<string | null>(null)
  $effect(() => {
    void arrived
    fitness((p) => (percent = p)).then(
      (f) => (all = f),
      (e) => (err = String(e)),
    )
  })

  const today = dayNumber(Date.now())
  const every = $derived(all?.rides ?? [])
  const first = $derived(every.length ? dayNumber(every[0].started_unix_ms) : today)
  const years = $derived(
    Array.from({ length: yearOf(today) - yearOf(first) + 1 }, (_, i) => yearOf(today) - i).filter((y) =>
      every.some((r) => yearOf(dayNumber(r.started_unix_ms)) === y),
    ),
  )
  let span = $state<Span>('lately')
  const days = $derived(daysOf(span, first, today))
  const spans = $derived<[Span, string][]>([
    ['lately', 'Last 12 Months'],
    ['all', 'All Time'],
    ...years.map((y): [Span, string] => [y, `${y}`]),
  ])

  // Fitness, fatigue and form: of every ride, as legs do not care where they were.
  const standing = $derived(standings(every, today))
  const now = $derived(standing.at(-1))
  const shown = $derived(standing.filter((s) => s.day >= days[0] && s.day <= days[1]))
  const marks = $derived(marksOf(days))
  const highs = $derived(scaleBetween(0, Math.max(0, ...shown.map((s) => Math.max(s.fitness, s.fatigue))), 30))
  const forms = $derived(
    scaleBetween(Math.min(-35, ...shown.map((s) => s.form)), Math.max(10, ...shown.map((s) => s.form)), 30),
  )
  const shades = $derived(
    BANDS.map((b, i) => ({ ...b, from: Math.max(b.from, forms.low), to: BANDS[i + 1]?.from ?? forms.high })),
  )
  let day = $state<number | null>(null)
  const there = $derived(day === null ? null : shown.find((s) => s.day === day))
  const told = $derived(
    there
      ? `${dayName(there.day)}: Fitness ${whole(there.fitness)}, Fatigue ${whole(there.fatigue)}, Form ${whole(there.form)} (${bandOf(there.form).name})`
      : 'Point at a graph to read it there.',
  )
  const from = $derived({
    power: every.filter((r) => r.load_from === 'power').length,
    heart: every.filter((r) => r.load_from === 'heart_rate').length,
    none: every.filter((r) => r.load === null).length,
  })

  // What was ridden: outdoors, indoors or both.
  let where = $state<'both' | 'outdoor' | 'indoor'>('both')
  let measure = $state<Measure>('distance')
  const m = $derived(MEASURES[measure])
  const rides = $derived(every.filter((r) => where === 'both' || r.outdoor === (where === 'outdoor')))
  const here = $derived(within(rides, days))
  const unknown = $derived(here.filter((r) => m.of(r) === null).length)
  const periods = $derived(periodsOf(rides, span, days))
  const rows = $derived(
    periods.map((p) => ({
      ...p,
      outdoor: total(p.rides.filter((r) => r.outdoor), measure),
      indoor: total(p.rides.filter((r) => !r.outdoor), measure),
      heart: heartOf(p.rides),
    })),
  )
  const amount = (n: number) => (measure === 'time' ? count(Math.round(n), 'hour') : `${whole(n)} ${m.unit}`)
  const bars = $derived(
    rows.map((r) => ({
      label: r.label,
      said: `${r.name}: ${amount(r.outdoor + r.indoor)}`,
      parts: [
        { colour: COLOUR.outdoor, value: r.outdoor },
        { colour: COLOUR.indoor, value: r.indoor },
      ],
    })),
  )
  const barScale = $derived(scaleBetween(0, Math.max(0, ...rows.map((r) => r.outdoor + r.indoor)), 1))
  let bar = $state<number | null>(null)
  const barTold = $derived.by(() => {
    const r = bar === null ? null : rows[bar]
    if (!r) return `${amount(total(here, measure))} in ${count(here.length, 'ride')}`
    const parts = where === 'both' ? ` (${amount(r.outdoor)} outdoors, ${amount(r.indoor)} indoors)` : ''
    return `${r.name}: ${amount(r.outdoor + r.indoor)}${parts} in ${count(r.rides.length, 'ride')}`
  })

  // Each year from nought, one over the other, by the day of the year.
  /** The year asked for, else this one, or last year while this has little to show. */
  const bright = $derived.by(() => {
    if (typeof span === 'number') return span
    const young = today - dayAt(yearOf(today), 0) < 60
    return (young ? years.find((y) => y < yearOf(today)) : undefined) ?? years[0]
  })
  const race = $derived(
    years
      .map((y) => {
        const points = runningTotal(rides, measure, daysOf(y, first, today))
        return { year: y, points: points.map(([d, v]): [number, number] => [d - dayAt(y, 0), v]) }
      })
      .reverse(),
  )
  const raceLines = $derived<Line[]>(
    // The bright one last, so that it is on top.
    [...race.filter((r) => r.year !== bright), ...race.filter((r) => r.year === bright)].map((r) => ({
      name: `${r.year}`,
      label: `${r.year}`,
      points: r.points,
      faint: r.year !== bright,
      colour: r.year === bright ? COLOUR.this : COLOUR.others,
    })),
  )
  const raceScale = $derived(scaleBetween(0, Math.max(0, ...race.map((r) => r.points[r.points.length - 1][1])), 1))
  const raceMarks = marksOf([dayAt(2023, 0), dayAt(2023, 11, 31)]).map((k) => ({ ...k, at: k.at - dayAt(2023, 0) }))
  let raceDay = $state<number | null>(null)
  const raceTold = $derived.by(() => {
    const d = raceDay
    if (d === null) return 'Point at the graph to compare the years.'
    const date = new Date(dayAt(2023, 0, 1 + d) * 864e5)
    const by = date.toLocaleDateString('en-GB', { timeZone: 'UTC', day: 'numeric', month: 'short' })
    const each = race
      .map((r) => [r.year, totalAt(r.points, d)] as const)
      .filter(([, v]) => v !== null)
      .reverse()
      .map(([y, v]) => `${y}: ${whole(v ?? 0)}`)
    return `By ${by}, ${m.unit}: ${each.join(', ')}`
  })

  const ever = $derived(runningTotal(rides, measure, [first, today]))
  const everScale = $derived(scaleBetween(0, ever[ever.length - 1][1], 1))
  let everDay = $state<number | null>(null)
  const everTold = $derived(
    everDay === null ? `${amount(ever[ever.length - 1][1])} so far` : `By ${dayName(everDay)}: ${amount(totalAt(ever, everDay) ?? 0)}`,
  )

  const hearts = $derived(rows.flatMap((r) => [r.heart.average, r.heart.highest]).filter((v) => v !== null))
  const heartScale = $derived(scaleBetween(Math.min(...hearts), Math.max(...hearts), 30))
  let beat = $state<number | null>(null)
  const bpm = (n: number | null) => (n === null ? '–' : `${whole(n)}`)
  const heartTold = $derived.by(() => {
    const r = beat === null ? null : rows[beat]
    const { average, highest } = r ? r.heart : heartOf(here)
    return `${r ? `${r.name}: average` : 'Average'} ${bpm(average)} bpm, highest ${bpm(highest)} bpm`
  })
  const heartLine = (of: 'average' | 'highest') => rows.map((r, i) => [i, r.heart[of]] as const)
</script>

{#snippet key(items: [string, string][])}
  <span class="key">
    {#each items as [name, colour] (name)}<span><i style:background={colour}></i>{name}</span>{/each}
  </span>
{/snippet}

<section class="fitness">
  <h1>Fitness</h1>
  {#if err}
    <p class="err" data-testid="fitness-error">{err}</p>
  {:else if !all}
    <p data-testid="fitness-reading">Reading your rides{percent === null ? '…' : `: ${percent}%`}</p>
    <progress max="100" value={percent ?? undefined}></progress>
  {:else if !every.length}
    <p>No rides yet. Simulated ones do not count. Rides from elsewhere can be brought in under Past Rides.</p>
  {:else if now}
    <div class="now" data-testid="fitness-now">
      <div><small>Fitness Today</small><b>{whole(now.fitness)}</b><small>The load of about six weeks</small></div>
      <div><small>Fatigue Today</small><b>{whole(now.fatigue)}</b><small>The load of about a week</small></div>
      <div>
        <small>Form Today</small>
        <b>{whole(now.form)} <span class="word" style:--colour={bandOf(now.form).colour}>{bandOf(now.form).name}</span></b>
        <small>{bandOf(now.form).meaning}</small>
      </div>
    </div>

    <div class="buttons" data-testid="spans">
      {#each spans as [to, label] (to)}
        <button class={span === to ? 'chosen' : 'ghost'} aria-pressed={span === to} onclick={() => (span = to)}>
          {label}
        </button>
      {/each}
    </div>

    <div class="card" data-testid="standing">
      <h2>Fitness and Fatigue {@render key([['Fitness', COLOUR.fitness], ['Fatigue', COLOUR.fatigue]])}</h2>
      <p class="told" data-testid="day-told">{told}</p>
      <Lines
        name="Fitness and Fatigue"
        lines={[
          { name: 'Fatigue', colour: COLOUR.fatigue, thin: span === 'all', points: shown.map((s) => [s.day, s.fatigue]) },
          { name: 'Fitness', colour: COLOUR.fitness, points: shown.map((s) => [s.day, s.fitness]) },
        ]}
        scale={highs}
        from={days[0]}
        to={days[1]}
        {marks}
        tall="14rem"
        picked={day}
        said={told}
        onPick={(d) => (day = d)}
      />
      <h2>Form {@render key([...BANDS].reverse().map((b) => [b.name, b.colour]))}</h2>
      <Lines
        name="Form"
        lines={[{ name: 'Form', colour: COLOUR.form, thin: span === 'all', points: shown.map((s) => [s.day, s.form]) }]}
        scale={forms}
        from={days[0]}
        to={days[1]}
        {marks}
        {shades}
        picked={day}
        said={told}
        onPick={(d) => (day = d)}
      />
      <p class="muted small" data-testid="load-from">
        Every ride has a training load: an hour as hard as you can ride for an hour is 100. {count(from.power, 'ride')}
        {from.power === 1 ? 'has' : 'have'} theirs from power, {whole(from.heart)} from heart rate{from.none
          ? `, and ${whole(from.none)} had neither, so ${from.none === 1 ? 'counts' : 'count'} for nothing`
          : ''}.
        {#if all.threshold_bpm}
          A heart rate of {whole(all.threshold_bpm)} counts as that hour. You can set it, and your FTP, under Rider and Home.
        {/if}
        Only cycling counts, and the first two months read low, as they start from nothing.
      </p>
    </div>

    <div class="pick">
      <h2>What You Rode</h2>
      <div class="buttons">
        {#each [['both', 'Everywhere'], ['outdoor', 'Outdoors'], ['indoor', 'Indoors']] as const as [to, label] (to)}
          <button class={where === to ? 'chosen' : 'ghost'} aria-pressed={where === to} onclick={() => (where = to)}>{label}</button>
        {/each}
      </div>
      <div class="buttons">
        {#each Object.entries(MEASURES) as [to, { name }] (to)}
          <button
            class={measure === to ? 'chosen' : 'ghost'}
            aria-pressed={measure === to}
            onclick={() => (measure = to as Measure)}>{name}</button
          >
        {/each}
      </div>
    </div>

    <div class="card" data-testid="split">
      <h2>
        {m.name} by {span === 'all' ? 'Year' : 'Month'}
        <small>{m.unit}</small>
        {#if where === 'both'}{@render key([['Outdoors', COLOUR.outdoor], ['Indoors', COLOUR.indoor]])}{/if}
      </h2>
      <p class="told" data-testid="bar-told">{barTold}</p>
      <Bars {bars} scale={barScale} picked={bar} onPick={(i) => (bar = i)} />
      {#if unknown}
        <p class="muted small" data-testid="unknown">
          {whole(unknown)} of these rides did not record {m.name.toLowerCase()}, so the true total is higher.
        </p>
      {/if}
    </div>

    <div class="card" data-testid="added-up">
      <h2>{m.name} Added Up, Year Against Year <small>{m.unit}</small></h2>
      <p class="told" data-testid="race-told">{raceTold}</p>
      <Lines
        name="{m.name} Added Up, Year Against Year"
        lines={raceLines}
        scale={raceScale}
        from={0}
        to={365}
        marks={raceMarks}
        tall="14rem"
        picked={raceDay}
        said={raceTold}
        onPick={(d) => (raceDay = d)}
      />
      {#if span === 'all'}
        <h2>{m.name} Added Up, All Time <small>{m.unit}</small></h2>
        <p class="told" data-testid="ever-told">{everTold}</p>
        <Lines
          name="{m.name} Added Up, All Time"
          lines={[{ name: m.name, colour: COLOUR.this, points: ever }]}
          scale={everScale}
          from={first}
          to={today}
          marks={marksOf([first, today])}
          picked={everDay}
          said={everTold}
          onPick={(d) => (everDay = d)}
        />
      {/if}
    </div>

    {#if hearts.length}
      <div class="card" data-testid="hearts">
        <h2>
          Heart Rate by {span === 'all' ? 'Year' : 'Month'}
          <small>bpm</small>
          {@render key([['Highest', COLOUR.highest], ['Average', COLOUR.average]])}
        </h2>
        <p class="told" data-testid="heart-told">{heartTold}</p>
        <Lines
          name="Heart Rate"
          lines={[
            { name: 'Highest', colour: COLOUR.highest, points: heartLine('highest'), dots: true },
            { name: 'Average', colour: COLOUR.average, points: heartLine('average'), dots: true },
          ]}
          scale={heartScale}
          from={0}
          to={Math.max(1, rows.length - 1)}
          marks={rows.map((r, at) => ({ at, label: r.label }))}
          picked={beat}
          said={heartTold}
          onPick={(i) => (beat = i === null || i < rows.length ? i : null)}
        />
      </div>
    {/if}

    <div class="card table">
      <table data-testid="figures">
        <thead>
          <tr>
            <th>{span === 'all' ? 'Year' : 'Month'}</th>
            <th>Rides</th>
            <th>Distance, km</th>
            <th>Time, hours</th>
            <th>Climbing, m</th>
            <th>Average bpm</th>
            <th>Highest bpm</th>
          </tr>
        </thead>
        <tbody>
          {#each rows as r (r.name)}
            <tr>
              <th>{r.name}</th>
              <td>{whole(r.rides.length)}</td>
              <td>{whole(total(r.rides, 'distance'))}</td>
              <td>{whole(total(r.rides, 'time'))}</td>
              <td>{whole(total(r.rides, 'climbing'))}</td>
              <td>{bpm(r.heart.average)}</td>
              <td>{bpm(r.heart.highest)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>

<style>
  .fitness {
    width: min(64rem, 92vw);
    margin: 2rem auto;
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }
  h1,
  h2,
  p {
    margin: 0;
  }
  h2 {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.3rem 0.7rem;
    font-size: 1.05rem;
  }
  h2 small {
    color: var(--muted);
    font-weight: 400;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .now {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(13rem, 1fr));
    gap: 0.8rem;
  }
  .now > div,
  .card {
    background: var(--panel);
    border-radius: 10px;
    padding: 0.9rem 1rem;
  }
  .now > div {
    display: flex;
    flex-direction: column;
  }
  .now b {
    font-family: var(--figures);
    font-size: 2.4rem;
    line-height: 1.2;
  }
  .now small {
    color: var(--muted);
  }
  .word {
    border-left: 5px solid var(--colour);
    padding-left: 0.5rem;
    margin-left: 0.3rem;
    font-size: 1.3rem;
    font-weight: 500;
    vertical-align: middle;
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }
  .told {
    /* Two lines, so that nothing moves as it fills. */
    min-height: 2.6em;
    line-height: 1.3;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .key {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 0.2rem 0.9rem;
    color: var(--muted);
    font-size: 0.9rem;
    font-weight: 400;
  }
  .key span {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
  }
  .key i {
    width: 0.8rem;
    height: 0.8rem;
    border-radius: 3px;
  }
  .pick {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.6rem 1.4rem;
    margin-top: 0.6rem;
  }
  .table {
    overflow-x: auto;
  }
  table {
    border-collapse: collapse;
    font-variant-numeric: tabular-nums;
  }
  th,
  td {
    padding: 0.35rem 0.8rem;
    text-align: right;
    font-weight: 400;
  }
  th:first-child {
    padding-left: 0;
    text-align: left;
    white-space: nowrap;
  }
  thead th {
    color: var(--muted);
    border-bottom: 1px solid var(--edge);
  }
  progress {
    width: 100%;
  }
</style>
