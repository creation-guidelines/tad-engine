-- A thing's answer to one of its eleven questions (tad q unanswered lists those left): its own words, or - for a
-- question answered by a row - another row of this base, which can be asked the same questions in turn. An answer
-- not yet known is said so: --says "not known yet", never left out. The answer of that thing to that question is
-- replaced.
-- --thing     string        the thing (tad q unanswered lists them)
-- --question  string        the question: q-which, q-what, q-where, q-whose, q-ask, q-whence, q-why, q-touch, q-until, q-may, q-proof
-- --says      string?       the answer in words
-- --to        string?       the answer as a row: a thing, or a decision, turn, research or item this base declares for it
-- --how       string?       how it is known: declared (the thing says so), read (from a file or output), observed (seen working), typed (said by someone)
-- --observed  date = today  the day it was seen
-- --by        string        who gave it
SELECT
  CASE
    WHEN $thing NOT IN (
      SELECT
        id
      FROM
        things
    ) THEN error(
      'no such thing: '
      || $thing
      || ' (ikb thing records one)'
    )
  END;

SELECT
  CASE
    WHEN $question NOT IN (
      SELECT
        id
      FROM
        thing_questions
    ) THEN error(
      'no such question: '
      || $question
    )
  END;

SELECT
  CASE
    WHEN ($says IS NULL) = ($to IS NULL) THEN error(
      'give the answer either in words (--says) or as a row (--to), not both and not neither'
    )
  END;

SELECT
  CASE
    WHEN $to IS NOT NULL
    AND (
      SELECT
        answered_by
      FROM
        thing_questions
      WHERE
        id = $question
    ) = 'words' THEN error(
      $question
      || ' is answered in words by the thing itself: --says'
    )
  END;

SELECT
  CASE
    WHEN $how IS NOT NULL
    AND $how NOT IN ('declared', 'read', 'observed', 'typed') THEN error(
      'how is declared, read, observed or typed: '
      || $how
    )
  END;

DELETE FROM thing_answers
WHERE
  thing = $thing
  AND question = $question;

INSERT INTO
  thing_answers (thing, question, says, "to", how, observed, "by")
VALUES
  (
    $thing,
    $question,
    $says,
    $to,
    $how,
    $observed,
    $by
  );
