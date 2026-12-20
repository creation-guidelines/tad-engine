-- What was learned, and from where: the question asked and what was found, condensed (a research of that id is
-- replaced).
-- --id        string   a-short-name
-- --question  string   what was asked
-- --found     string   what was found, condensed
-- --sources   string?  where it came from: sources' ids or places, comma-separated
-- --date      date?    when (today when not given)
SELECT
  CASE
    WHEN coalesce(trim($id), '') = '' THEN error('a research needs its id: --id')
  END;

SELECT
  CASE
    WHEN coalesce(trim($found), '') = '' THEN error('a research is what was found: --found')
  END;

DELETE FROM research
WHERE
  id = $id;

INSERT INTO
  research (id, question, found, sources, date)
VALUES
  (
    $id,
    $question,
    $found,
    $sources,
    coalesce($date, current_date)
  );
