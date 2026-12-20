-- An item of work ahead of tad, or done (an item of that id is replaced).
-- --id        string   a-short-name
-- --title     string   what it is
-- --status    string = open  open, next, in-progress, done or dropped
-- --note      string   where it stands, and the next step
-- --opened    date?    when it was opened (today when not given)
-- --waits-on  string?  what it waits on outside this base
-- --serves    string?  what it serves
SELECT
  CASE
    WHEN coalesce(trim($id), '') = '' THEN error('an item needs its id: --id')
  END;

DELETE FROM backlog
WHERE
  id = $id;

INSERT INTO
  backlog (id, title, status, note, opened, waits_on, serves)
VALUES
  (
    $id,
    $title,
    $status,
    $note,
    coalesce($opened, current_date),
    $waits_on,
    $serves
  );
