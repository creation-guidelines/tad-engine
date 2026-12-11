-- One record whole, by its id, from whichever table holds it: every field, as JSON.
-- --id  string  the record's id (next names them)
SELECT
  'backlog' AS "table",
  to_json(r) AS "row"
FROM
  backlog r
WHERE
  id = $id
UNION ALL
SELECT
  'decisions',
  to_json(r)
FROM
  decisions r
WHERE
  id = $id
UNION ALL
SELECT
  'research',
  to_json(r)
FROM
  research r
WHERE
  id = $id
UNION ALL
SELECT
  'session_log',
  to_json(r)
FROM
  session_log r
WHERE
  id = $id
UNION ALL
SELECT
  'concepts',
  to_json(r)
FROM
  concepts r
WHERE
  id = $id
UNION ALL
SELECT
  'sources',
  to_json(r)
FROM
  sources r
WHERE
  id = $id
UNION ALL
SELECT
  'milestones',
  to_json(r)
FROM
  milestones r
WHERE
  id = $id
UNION ALL
SELECT
  'vocabulary',
  to_json(r)
FROM
  vocabulary r
WHERE
  id = $id
UNION ALL
SELECT
  'workings',
  to_json(r)
FROM
  workings r
WHERE
  id = $id;
