-- The work ahead, in the order it is taken: in progress first, then by rank (an open item with no rank is a
-- finding not yet ranked, shown first among the open so it is not passed by), then the oldest. `blocked_on`
-- names the items of this base it still waits on (those in blocked_by not yet done or dropped). Then row --id ID for an item whole.
SELECT
  b.rank,
  b.id,
  b.status,
  b.title,
  (
    SELECT
      string_agg(trim(t.x), ', ')
    FROM
      unnest(string_split(b.blocked_by, ',')) AS t (x)
    WHERE
      trim(t.x) <> ''
      AND NOT EXISTS (
        SELECT
          1
        FROM
          backlog d
        WHERE
          d.id = trim(t.x)
          AND d.status IN ('done', 'dropped')
      )
  ) AS blocked_on
FROM
  backlog b
WHERE
  b.status NOT IN ('done', 'dropped')
ORDER BY
  b.status = 'in-progress' DESC,
  b.rank IS NOT NULL,
  b.rank,
  b.opened,
  b.id;
