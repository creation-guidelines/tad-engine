// The viewer of a tad base (tad view build; decision 2026-12-11-tad-view-in-the-browser).
// Plain JavaScript, no build step. Everything about the base comes from tad-view.json, made by tad from
// the declaration: this page re-derives nothing. DuckDB-Wasm runs the very script `tad sql` runs, over the
// base's files as they are in git, in this browser; nothing is kept - reload and it is as it was.
//
// Every view has a link, the fragment of the address:
//   (none)                  the index: tables with their counts, the named queries
//   #t=TABLE[&f=TEXT][&s=FIELD[&desc=1]][&p=N]   a table, filtered, sorted, paged
//   #r=TABLE/KEY            a row (KEY: the key's values, each encoded, joined by /); TABLE may be a list
//                           A,B (the first holding it) or * (any table) - it resolves to the row's own link
//   #q=NAME[&p.PARAM=VALUE]   a named query as a form, run when its required parameters are given; its
//                           parameters ride under p. so that none can collide with the keys of the views
//   #sql=STATEMENT          free SQL, read-only (the engine's own reading of it is the gate)

const PAGE = 50; // rows of a table on a page
const SHOWN = 1000; // rows of a result shown

const $ = (id) => document.getElementById(id);
const quote = (name) => `"${String(name).replaceAll('"', '""')}"`;
const link = (params) => '#' + new URLSearchParams(Object.entries(params).filter(([, v]) => v !== undefined && v !== null)).toString();
const fileUrl = (t) => t.file.split('/').map(encodeURIComponent).join('/'); // a table's name is its file's: encoded in an address
const rowLink = (table, parts) => link({ r: `${table}/${parts.map(encodeURIComponent).join('/')}` });

/** A DOM element; children are nodes or text, never markup: data is never read as HTML. */
function h(tag, attrs = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === false || v === null || v === undefined) continue;
    if (k === 'class') el.className = v;
    else if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else el.setAttribute(k, v === true ? '' : v);
  }
  for (const kid of kids.flat(Infinity)) {
    if (kid === null || kid === undefined || kid === false) continue;
    el.append(kid instanceof Node ? kid : document.createTextNode(String(kid)));
  }
  return el;
}

// ---- the engine --------------------------------------------------------------------------------------

let manifest;
let conn;
let tables = {}; // name -> manifest table
let refsFrom = {}; // table -> field -> [target tables]
let citedBy = {}; // table -> [{ table, field }]

/** An address in the manifest as the browser takes it: a path is the folder's, an address is its own. */
const absolute = (path) => new URL(path, location.href).href;

/** The engine's own bundles where the folder holds the engine (tad view build --engine local), else the CDN's. */
function bundles(duckdb) {
  const local = manifest.engine.local;
  if (!local) return duckdb.getJsDelivrBundles();
  const of = (b) => ({ mainModule: absolute(b.wasm), mainWorker: absolute(b.worker) });
  return { mvp: of(local.mvp), eh: of(local.eh) };
}

async function startEngine() {
  const duckdb = await import(absolute(manifest.engine.module));
  const bundle = await duckdb.selectBundle(bundles(duckdb));
  // a worker cannot start from another origin (the CDN's): a same-origin blob that imports it
  const sameOrigin = new URL(bundle.mainWorker).origin === location.origin;
  const workerUrl = sameOrigin
    ? bundle.mainWorker
    : URL.createObjectURL(
        new Blob([`importScripts(${JSON.stringify(bundle.mainWorker)});`], { type: 'text/javascript' }),
      );
  const db = new duckdb.AsyncDuckDB(new duckdb.VoidLogger(), new Worker(workerUrl));
  await db.instantiate(bundle.mainModule, bundle.pthreadWorker);
  if (!sameOrigin) URL.revokeObjectURL(workerUrl);
  // each table's file is fetched whole and handed over: the engine makes no range requests, which not every
  // browser and static host answers alike (Firefox is the target), and a file that is not there is empty
  await Promise.all(
    manifest.tables.map(async (t) => {
      const response = await fetch(fileUrl(t));
      const bytes = response.ok ? new Uint8Array(await response.arrayBuffer()) : new Uint8Array();
      await db.registerFileBuffer(t.file, bytes);
    }),
  );
  conn = await db.connect();
  // where the folder holds the engine it holds the json extension too: the engine looks there, not at DuckDB's
  if (manifest.engine.local) {
    await conn.query(`SET custom_extension_repository = '${absolute(manifest.engine.local.extensions).replaceAll("'", "''")}'`);
  }
  for (const statement of manifest.load.split('\n').filter((s) => s.trim())) await conn.query(statement);
}

/** Runs a statement, with values for its ? when given; the result as columns and rows of plain values. */
async function run(sql, values = []) {
  let result;
  if (values.length) {
    const statement = await conn.prepare(sql);
    try {
      result = await statement.query(...values);
    } finally {
      await statement.close();
    }
  } else {
    result = await conn.query(sql);
  }
  const fields = result.schema.fields;
  const vectors = fields.map((_, i) => result.getChildAt(i));
  const rows = [];
  for (let r = 0; r < result.numRows; r++) rows.push(vectors.map((v, i) => plain(v.get(r), fields[i].type)));
  return { columns: fields.map((f) => f.name), rows };
}

// Arrow's type ids for the values that are not plain in JavaScript
const ARROW = { decimal: 7, date: 8, timestamp: 10, list: 12, struct: 13, fixedList: 16, map: 17 };

/** A decimal as digits, the point put where its scale says. */
function decimal(v, scale) {
  let digits = String(v);
  if (!scale) return digits;
  const negative = digits.startsWith('-');
  if (negative) digits = digits.slice(1);
  digits = digits.padStart(scale + 1, '0');
  return `${negative ? '-' : ''}${digits.slice(0, -scale)}.${digits.slice(-scale)}`;
}

const json = (v) => JSON.stringify(v, (_, x) => (typeof x === 'bigint' ? x.toString() : x));

/** A value the engine gave, as a string, a number, null, or a list of such. */
function plain(v, type) {
  if (v === null || v === undefined) return null;
  switch (type?.typeId) {
    case ARROW.decimal:
      return decimal(v, type.scale);
    case ARROW.list:
    case ARROW.fixedList:
      return Array.from(v.toArray(), (x) => plain(x, type.children?.[0]?.type));
    case ARROW.struct:
    case ARROW.map:
      return json(typeof v.toJSON === 'function' ? v.toJSON() : v);
    case ARROW.date:
      if (typeof v === 'number') return new Date(v).toISOString().slice(0, 10);
      break;
    case ARROW.timestamp:
      if (typeof v === 'number') return new Date(v).toISOString().replace('T', ' ').replace('.000Z', '');
      break;
  }
  if (typeof v === 'bigint') return Number.isSafeInteger(Number(v)) ? Number(v) : v.toString();
  if (typeof v === 'number' || typeof v === 'string' || typeof v === 'boolean') return v;
  if (v instanceof Date) return v.toISOString().slice(0, 10);
  return String(v);
}

const scalar = async (sql, values) => (await run(sql, values)).rows[0]?.[0];

// ---- what the manifest says, indexed -----------------------------------------------------------------

function index() {
  tables = Object.fromEntries(manifest.tables.map((t) => [t.name, t]));
  for (const t of manifest.tables) {
    refsFrom[t.name] = {};
    citedBy[t.name] = [];
  }
  for (const r of manifest.references) {
    const [table, field] = r.field.split('.');
    if (!refsFrom[table]) continue;
    refsFrom[table][field] = r.to;
    for (const to of r.to) citedBy[to]?.push({ table, field });
  }
}

const isList = (table, field) => tables[table].fields.find((f) => f.name === field)?.sql_type.endsWith('[]');

/** Where a value of a referencing field leads: the row it names, or a search where the key is not one field. */
function referenceHref(to, value) {
  const keyed = to.filter((t) => tables[t].key.length === 1 && tables[t].key[0] === tables[t].name_field);
  if (keyed.length === to.length) return rowLink(to.join(','), [String(value)]);
  return link({ t: to[0], f: String(value) });
}

// ---- cells and tables --------------------------------------------------------------------------------

const isUrl = (s) => typeof s === 'string' && /^https?:\/\/\S+$/.test(s);

function atom(v, { to, whole, column } = {}) {
  if (to) return h('a', { href: referenceHref(to, v) }, String(v));
  if (column === 'id' && typeof v === 'string') return h('a', { href: rowLink('*', [v]) }, v);
  if (isUrl(v)) return h('a', { href: v, rel: 'noopener noreferrer' }, v);
  return typeof v === 'string' && !whole && v.length > 160 ? h('span', { title: v }, v.slice(0, 160) + '...') : String(v);
}

/** A cell: null as such, a list as its items, a reference as a link. */
function cell(v, opts = {}) {
  if (v === null) return h('td', { class: 'null' }, 'null');
  if ((typeof v === 'number' || (typeof v === 'string' && v.length <= 14)) && !opts.to) return h('td', { class: 'short' }, atom(v, opts));
  if (Array.isArray(v)) return h('td', {}, v.flatMap((x, i) => [i ? ', ' : '', atom(x, opts)]));
  return h('td', {}, atom(v, opts));
}

/** A result as a table; `address` gives a row's link, `sortable` the header links; `refs` the reference fields. */
function resultTable(result, { refs = {}, header } = {}) {
  return h(
    'div',
    { class: 'scroll' },
    h(
      'table',
      {},
      h('tr', {}, result.columns.map((c, i) => h('th', {}, header ? header(c, i) : c))),
      result.rows.map((row) =>
        h('tr', {}, row.map((v, i) => cell(v, { to: refs[result.columns[i]], column: result.columns[i] }))),
      ),
    ),
  );
}

const countOf = async (sql, values) => Number(await scalar(sql, values));

// ---- views -------------------------------------------------------------------------------------------

async function indexView() {
  const counts = await Promise.all(manifest.tables.map((t) => countOf(`SELECT count(*) FROM ${quote(t.name)}`)));
  const queries = Object.entries(manifest.queries);
  return h(
    'div',
    {},
    h('h2', {}, 'Tables'),
    h(
      'table',
      {},
      h('tr', {}, h('th', {}, 'table'), h('th', {}, 'rows'), h('th', {}, 'key'), h('th', {}, 'file')),
      manifest.tables.map((t, i) =>
        h(
          'tr',
          {},
          h('td', {}, h('a', { href: link({ t: t.name }) }, t.name)),
          h('td', {}, counts[i]),
          h('td', {}, t.key.join(', ')),
          h('td', {}, h('a', { href: fileUrl(t) }, t.file)),
        ),
      ),
    ),
    queries.length ? h('h2', {}, 'Named queries') : null,
    queries.length
      ? h(
          'table',
          {},
          queries.map(([name, q]) =>
            h('tr', {}, h('td', {}, h('a', { href: link({ q: name }) }, name)), h('td', {}, q.about)),
          ),
        )
      : null,
    h('p', {}, h('a', { href: link({ sql: '' }) }, 'Ask in SQL')),
  );
}

async function tableView(name, p) {
  const t = tables[name];
  if (!t) throw new Error(`no table ${name}`);
  const asked = Number(p.get('p'));
  const page = Number.isInteger(asked) && asked >= 1 ? asked : 1;
  const filter = p.get('f') || '';
  const sort = t.fields.some((f) => f.name === p.get('s')) ? p.get('s') : null;
  const desc = p.get('desc') === '1';
  const text = t.fields.map((f) => `CAST(${quote(f.name)} AS VARCHAR)`).join(', ');
  const where = filter ? `WHERE contains(lower(concat_ws(' ', ${text})), lower(?))` : '';
  const values = filter ? [filter] : [];
  const total = await countOf(`SELECT count(*) FROM ${quote(name)} ${where}`, values);
  const order = `ORDER BY ${sort ? `${quote(sort)} ${desc ? 'DESC' : 'ASC'} NULLS LAST, ` : ''}rowid`;
  const result = await run(
    `SELECT * FROM ${quote(name)} ${where} ${order} LIMIT ${PAGE} OFFSET ${(page - 1) * PAGE}`,
    values,
  );
  const pages = Math.max(1, Math.ceil(total / PAGE));
  const here = (extra) => {
    const q = { t: name };
    if (filter) q.f = filter;
    if (sort) q.s = sort;
    if (sort && desc) q.desc = '1';
    return link({ ...q, ...extra });
  };
  const sortLink = (c) =>
    h(
      'a',
      { href: here({ s: c, desc: sort === c && !desc ? '1' : undefined, p: undefined }) },
      c + (sort === c ? (desc ? ' ▾' : ' ▴') : ''),
    );
  const addresses = result.rows.map((row) => t.key.map((k) => String(row[result.columns.indexOf(k)])));
  const table = resultTable(result, { refs: refsFrom[name], header: sortLink });
  [...table.querySelectorAll('tr')].slice(1).forEach((tr, i) => {
    // a row's first cell opens it
    const first = tr.firstElementChild;
    first.prepend(h('a', { href: rowLink(name, addresses[i]), title: 'open the row' }, '↗ '));
  });
  return h(
    'div',
    {},
    h('h2', {}, name, ' ', h('span', { class: 'dim' }, `${total} rows`)),
    h(
      'form',
      {
        class: 'bar',
        style: 'display:flex',
        onsubmit: (e) => {
          e.preventDefault();
          location.hash = link({ t: name, f: new FormData(e.target).get('f') });
        },
      },
      h('input', { name: 'f', value: filter, placeholder: 'filter by text', size: 30 }),
      h('button', {}, 'Filter'),
      filter ? h('a', { href: link({ t: name }) }, 'clear') : null,
      h('a', { href: fileUrl(t), class: 'dim' }, 'the file'),
    ),
    table,
    h(
      'div',
      { class: 'bar' },
      page > 1 ? h('a', { href: here({ p: page - 1 }) }, '← previous') : null,
      h('span', { class: 'dim' }, `page ${page} of ${pages}`),
      page < pages ? h('a', { href: here({ p: page + 1 }) }, 'next →') : null,
    ),
  );
}

/** Where a row of one of `names` (or of any table, for *) named by `parts` is, or null. */
async function findRow(names, parts) {
  const candidates = names.length === 1 && names[0] === '*' ? manifest.tables.map((t) => t.name) : names;
  for (const name of candidates) {
    const t = tables[name];
    if (!t) continue;
    const by = t.key.length === parts.length ? t.key : [t.name_field];
    if (by.length !== parts.length) continue;
    const where = by.map((k) => `CAST(${quote(k)} AS VARCHAR) = ?`).join(' AND ');
    const found = await run(`SELECT * FROM ${quote(name)} WHERE ${where} LIMIT 1`, parts);
    if (found.rows.length) return { table: name, result: found };
  }
  return null;
}

async function rowView(address) {
  const [tableList, ...encoded] = address.split('/');
  const parts = encoded.map(decodeURIComponent);
  const hit = await findRow(tableList.split(','), parts);
  if (!hit) return h('p', { class: 'bad' }, `No row ${parts.join(' / ')} in ${tableList}.`);
  const { table, result } = hit;
  const t = tables[table];
  const keyParts = t.key.map((k) => String(result.rows[0][result.columns.indexOf(k)]));
  if (tableList !== table || keyParts.join('/') !== parts.join('/')) {
    // the address named it by a list, or by its name field: send the reader to its own link
    history.replaceState(null, '', rowLink(table, keyParts));
  }
  const fields = result.columns.map((c, i) =>
    h(
      'tr',
      {},
      h('th', {}, c),
      cell(result.rows[0][i], { to: refsFrom[table][c], whole: true }),
    ),
  );
  const nameValue = String(result.rows[0][result.columns.indexOf(t.name_field)] ?? keyParts[0]);
  const citing = await Promise.all(
    citedBy[table].map(async ({ table: from, field }) => {
      const match = isList(from, field)
        ? `list_contains(${quote(field)}, ?)`
        : `CAST(${quote(field)} AS VARCHAR) = ?`;
      const keys = tables[from].key.map(quote).join(', ');
      const [found, n] = await Promise.all([
        run(`SELECT ${keys} FROM ${quote(from)} WHERE ${match} ORDER BY rowid LIMIT 50`, [nameValue]),
        countOf(`SELECT count(*) FROM ${quote(from)} WHERE ${match}`, [nameValue]),
      ]);
      return { from, field, n, rows: found.rows };
    }),
  );
  const cited = citing.filter((c) => c.n > 0);
  return h(
    'div',
    {},
    h('h2', {}, h('a', { href: link({ t: table }) }, table), ' / ', keyParts.join(' / ')),
    h('div', { class: 'scroll' }, h('table', { class: 'fields' }, fields)),
    h('h2', {}, 'Cited by'),
    cited.length
      ? cited.map(({ from, field, n, rows }) =>
          h(
            'div',
            {},
            h(
              'p',
              {},
              h('a', { href: link({ t: from, f: nameValue }) }, `${from}.${field}`),
              ' ',
              h('span', { class: 'dim' }, `${n} row${n === 1 ? '' : 's'}`),
            ),
            h(
              'ul',
              {},
              rows.map((row) =>
                h('li', {}, h('a', { href: rowLink(from, row.map(String)) }, row.map(String).join(' / '))),
              ),
            ),
          ),
        )
      : h('p', { class: 'dim' }, 'No row of this base names this one.'),
  );
}

// ---- named queries -----------------------------------------------------------------------------------

function inputFor(param) {
  const common = { name: param.name, id: `p-${param.name}`, required: param.required ? true : null };
  if (param.type === 'DATE') return h('input', { ...common, type: 'date' });
  if (param.type === 'BIGINT') return h('input', { ...common, type: 'number', step: '1' });
  if (param.type === 'DOUBLE') return h('input', { ...common, type: 'number', step: 'any' });
  if (param.type === 'BOOLEAN') {
    return h('select', common, h('option', { value: '' }, ''), h('option', { value: 'true' }, 'true'), h('option', { value: 'false' }, 'false'));
  }
  return h('input', { ...common, type: 'text', size: 40, placeholder: param.type === 'VARCHAR[]' ? 'a, b, c' : '' });
}

/** Sets each parameter's variable the way the manifest says: given text prepared, nothing as its default. */
async function setVariables(query, p) {
  for (const param of query.params) {
    const given = (p.get('p.' + param.name) ?? '').trim();
    const set = `SET VARIABLE ${param.variable} =`;
    if (given !== '') {
      const statement = await conn.prepare(`${set} ${param.from_text}`);
      try {
        await statement.query(given);
      } finally {
        await statement.close();
      }
    } else if (param.when_empty !== undefined && param.when_empty !== null) {
      await conn.query(`${set} ${param.when_empty}`);
    } else {
      throw new Error(`--${param.name} is needed (${param.type})`);
    }
  }
}

async function queryView(name, p) {
  const query = manifest.queries[name];
  if (!query) return h('p', { class: 'bad' }, `No named query ${name}.`);
  const inputs = query.params.map((param) => {
    const input = inputFor(param);
    if (p.get('p.' + param.name) !== null) input.value = p.get('p.' + param.name);
    return [
      h('label', { for: `p-${param.name}`, title: param.about }, `--${param.name}`, h('span', { class: 'dim' }, ` ${param.type}${param.required ? '' : '?'}`)),
      h('span', {}, input, ' ', h('span', { class: 'dim' }, param.about, param.default ? ` (default ${param.default})` : '')),
    ];
  });
  const form = h(
    'form',
    {
      onsubmit: (e) => {
        e.preventDefault();
        const q = { q: name };
        for (const [k, v] of new FormData(e.target)) if (v !== '') q['p.' + k] = v;
        location.hash = link(q);
      },
    },
    inputs,
    h('div', { class: 'wide' }, h('button', {}, 'Run')),
  );
  const needed = query.params.filter((param) => param.required && !(p.get('p.' + param.name) ?? '').trim());
  let out = null;
  if (!needed.length) {
    try {
      await setVariables(query, p);
      const result = await run(query.sql.replace(/;\s*$/, ''));
      out = resultBlock(result);
    } catch (e) {
      out = h('p', { class: 'bad' }, e.message);
    }
  }
  return h(
    'div',
    {},
    h('h2', {}, name),
    h('p', {}, query.about),
    form,
    out,
    h('details', {}, h('summary', {}, 'its SQL'), h('pre', {}, query.sql)),
  );
}

// ---- free SQL ----------------------------------------------------------------------------------------

/**
 * Free SQL is read-only, and only the engine says what is: the gate is the manifest's query (tad's, tested in
 * Rust), run on the very text that will be run. Nothing is read out of the text here - a comment or a string
 * that looks like one decides nothing. What is not accepted is not run.
 */
async function assertReadOnly(statement) {
  const [ok, why] = (await run(manifest.read_only, [statement])).rows[0];
  if (ok !== true) throw new Error(`Read-only: one statement that only reads (SELECT, WITH, FROM, VALUES, DESCRIBE, SHOW). ${why ?? ''}`.trim());
}

function resultBlock(result) {
  const shown = { columns: result.columns, rows: result.rows.slice(0, SHOWN) };
  return h(
    'div',
    {},
    h('p', { class: 'dim' }, `${result.rows.length} row${result.rows.length === 1 ? '' : 's'}`, result.rows.length > SHOWN ? `, the first ${SHOWN} shown` : ''),
    resultTable(shown),
  );
}

async function sqlView(p) {
  const sql = p.get('sql') ?? '';
  const area = h('textarea', { name: 'sql', spellcheck: 'false', placeholder: 'SELECT status, count(*) FROM backlog GROUP BY 1' }, sql);
  const submit = () => (location.hash = link({ sql: area.value }));
  area.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      submit();
    }
  });
  let out = null;
  if (sql.trim()) {
    try {
      const statement = sql.trim(); // what is checked is what is run
      await assertReadOnly(statement);
      out = resultBlock(await run(statement));
    } catch (e) {
      out = h('p', { class: 'bad' }, e.message);
    }
  }
  return h(
    'div',
    {},
    h('h2', {}, 'SQL'),
    h('p', { class: 'dim' }, 'DuckDB, over the tables as they are in git. Read-only; nothing is kept. Ctrl+Enter runs.'),
    area,
    h('div', { class: 'bar' }, h('button', { onclick: submit }, 'Run'), h('span', { class: 'dim' }, 'Tables: ', manifest.tables.map((t, i) => [i ? ', ' : '', h('code', {}, t.name)]))),
    out,
  );
}

// ---- the route ---------------------------------------------------------------------------------------

async function route() {
  const p = new URLSearchParams(location.hash.slice(1));
  const app = $('app');
  let view;
  try {
    if (p.has('t')) view = await tableView(p.get('t'), p);
    else if (p.has('r')) view = await rowView(p.get('r'));
    else if (p.has('q')) view = await queryView(p.get('q'), p);
    else if (p.has('sql')) view = await sqlView(p);
    else view = await indexView();
  } catch (e) {
    view = h('p', { class: 'bad' }, e.message ?? String(e));
  }
  app.replaceChildren(view);
}

async function main() {
  const app = $('app');
  try {
    manifest = await (await fetch('tad-view.json')).json();
  } catch (e) {
    app.replaceChildren(h('p', { class: 'bad' }, `tad-view.json could not be read: ${e.message}. Serve this folder with a web server - a file:// address cannot load it.`));
    return;
  }
  document.title = manifest.title ?? 'tad base';
  $('title').textContent = manifest.title ?? 'tad base';
  $('nav').append(h('a', { href: '#' }, 'tables'), ' ', h('a', { href: link({ sql: '' }) }, 'sql'), ' ', ...Object.keys(manifest.queries).length ? [h('a', { href: link({ q: Object.keys(manifest.queries)[0] }) }, 'queries')] : []);
  index();
  app.replaceChildren(h('p', { class: 'dim' }, `Loading DuckDB-Wasm ${manifest.engine.version} (about ${manifest.engine.local ? '36' : '7'} MB the first time) and the tables...`));
  try {
    await startEngine();
  } catch (e) {
    app.replaceChildren(h('p', { class: 'bad' }, `The engine did not start: ${e.message ?? e}`));
    return;
  }
  $('foot').append(` DuckDB-Wasm ${manifest.engine.version}, ${await scalar('SELECT version()')}.`);
  window.addEventListener('hashchange', route);
  await route();
}

main();
