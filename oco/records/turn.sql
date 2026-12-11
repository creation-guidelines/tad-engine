-- The author's turn as said: his words verbatim with the moment he said them, tied with --about to the decision,
-- research or item it led to (a turn that spans projects goes where its question is owned; the others point to it
-- in their own turn's about). The id is made from the moment when not given (an entry of that id is replaced).
-- --at     string        when it was said, with its offset: date -Is, or "2026-12-02T14:05:00+01:00"
-- --text   string        his words, verbatim
-- --by     string = author  who said it
-- --about  string?       what it led to or is about (tad q about lists the subjects)
-- --after  string?       the turn before it in the same talk (its id)
-- --id     string?       YYYY-MM-DD-HHMMSS, made from --at when not given
SELECT
  CASE
    WHEN try_cast ($at AS TIMESTAMPTZ) IS NULL THEN error(
      'at is not a time with an offset: '
      || $at
      || ' (date -Is gives one)'
    )
  END;

SELECT
  CASE
    WHEN coalesce(trim($text), '') = '' THEN error('a turn is his words verbatim: --text')
  END;

DELETE FROM turns
WHERE
  id = coalesce(
    $id,
    substr($at, 1, 10)
    || '-'
    || substr($at, 12, 2)
    || substr($at, 15, 2)
    || substr($at, 18, 2)
  );

INSERT INTO
  turns (id, "at", "by", text, about, after)
VALUES
  (
    coalesce(
      $id,
      substr($at, 1, 10)
      || '-'
      || substr($at, 12, 2)
      || substr($at, 15, 2)
      || substr($at, 18, 2)
    ),
    $at,
    $by,
    $text,
    $about,
    $after
  );
