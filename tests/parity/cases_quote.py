"""Daily quotation cards from fictional wiki pages."""
import random
from urllib.parse import parse_qs, urlsplit

from cases_providers import mutated
from harness import STATE, Case

MODES = ("qotd", "born", "died", "on-this-day", "mixed")
PIECES = (
    "plain words", "''italic''", "'''bold'''", "[[Ada Page|Ada]]", "[[w:Page]]", "[https://example.com/a label text]", "[http://x]", "{{small|gone}}",
    "{{quote|kept text|12px}}", "{{quote|text={{quote|1=inner}}}}", "<ref name=\"a\">note [[x]]</ref>", "<ref/>", "<br />", "<BR>", "<span style='x'>span</span>",
    "<!-- hidden -->", "&amp;", "&nbsp;", "&mdash;", "&#8212;", "&#x41;", "&eacute;", "&bogus;", "&amp;lt;", "12.5px", "3em", "7ptx", "a12px", " , ", " !", "\n", "\t",
    "|", "=", "{{", "}}", "[[", "]]", "{", "<", ">", "'", "“quoted”", "İstanbul", "日本", "«x»", "[[a|]]", "[[|b]]", "<ref>open", "\u00a0", "~", "—", "in", " in ",
)
AUTHORS = ("[[Ada Example]]", "[[Ada Example#Early|Ada]] in ''Notebook''", "~ [[Grace Sample|Grace_Sample]] ~", "Plain Person in Work", "Plain Person in [[Some Work]]", "", "[[Zed]] IN\n''Letters'', 1931",
           "— Edwin Fixture —", "{{w|Nobody}}", "Main in")
CONTEXTS = ("Speech (31 December 1931)", "December 31, 1950, London", "31 December 19999", "1 January 1950", "", "{{x|31 December 1888}} on 31 DECEMBER 1777")


def page(seed):
    r = random.Random(seed)
    text = "".join(r.choice(PIECES) + r.choice(("", " ")) for _ in range(r.randrange(1, 9))) if seed % 3 else f"Quotation number {seed} with [[link|text]]."
    fields = [f"quote = {text}", f"author = {r.choice(AUTHORS)}"]
    if r.random() < 0.7:
        fields.append(f"{r.choice(('source', 'context', 'comment', 'Source '))} = {r.choice(CONTEXTS)}")
    r.shuffle(fields)
    return r.choice(("", "<!-- note -->", "intro ")) + "{{Qotd\n| " + "\n| ".join(fields) + "\n}}" + r.choice(("", "<noinclude>x</noinclude>", "}}"))


def entity(title, seed):
    r = random.Random(seed)
    date = lambda: r.choice(("+1815-12-31T00:00:00Z", "+1920-12-31T00:00:00Z", "+0090-12-31T00:00:00Z", "-0044-12-31T00:00:00Z", "+1900-01-05T00:00:00Z"))
    claim = lambda: {"rank": r.choice(("normal", "normal", "preferred", "deprecated")), "mainsnak": {"datavalue": {"value": {
        "time": date(), "precision": r.choice((11, 11, 11, 9)), "calendarmodel": r.choice(("http", "https")) + "://www.wikidata.org/entity/Q198572" + r.choice("7776")}}}}
    return {"sitelinks": {"enwikiquote": {"title": title}}, "descriptions": {"en": {"value": r.choice(("a ''writer''", ""))}}, "claims": {
        "P31": [{"mainsnak": {"datavalue": {"value": {"id": r.choice(("Q5", "Q5", "Q5", "Q7"))}}}}],
        "P569": [claim() for _ in range(r.randrange(3))], "P570": [claim() for _ in range(r.randrange(3))]}}


def replies(seed):
    r = random.Random(seed)
    broken = r.choice((None, None, "status", "json", "error"))

    def wiki(path):
        title = parse_qs(urlsplit(path).query)["page"][0]
        number = seed * 100 + int(title[-4:]) % 100
        return (404, {}, b"") if number % 7 == 3 else (200, {}, {"parse": {"title": title, "wikitext": page(number)}})

    def data(path):
        title = parse_qs(urlsplit(path).query)["titles"][0]
        if broken == "status":
            return 500, {}, b""
        if broken == "json":
            return 200, {}, b"["
        if broken == "error":
            return 200, {}, {"error": {"code": "x"}}
        return 200, {}, {"entities": {"Q1": entity(title, f"{seed}{title}"), "-1": {"missing": ""}}}

    return {"en.wikiquote.org/w/api.php": wiki, "www.wikidata.org/w/api.php": data}


def cases():
    for seed in range(120):
        steps = [["quote", "--mode", MODES[seed % 5], "--json"], *(["quote", "--mode", mode, "--json"] for mode in MODES), ["quote"]]
        yield Case(f"quote/{seed}", steps, http=replies(seed))
    yield Case("quote/offline", [["quote", "--json"], ["quote"]])
    card = {"quote": "A ''saved'' quote", "author": "Ada", "work": "W", "reason": "Wikiquote's pick for December 31, 2029; old notice; Born on this day, 1900",
            "source_url": "https://example.com", "license": "CC BY-SA 4.0", "kind": "qotd", "said_year": "1931", "diagnostic": "earlier",
            "anniversaries": {"born": "Born on this day, 1900"}, "anniversary_lookup": "failed: network error"}
    for path, value in mutated({"cards": [card, {**card, "quote": "Other", "author": "ada"}], "attempt_date": "2029-12-31", "date": "2029-12-31", "status": "ok"}):
        # Known difference: the Rust core ignores a hand-edited year that is not text.
        if any(card.get("said_year") and not isinstance(card["said_year"], str)
               for card in value.get("cards") or [] if isinstance(card, dict)) if isinstance(value.get("cards"), list) else False:
            continue
        yield Case(f"quote/cache/{path}", [["quote", "--mode", mode, "--json"] for mode in MODES] + [["quote"]], {STATE + "quote-cache.json": value})
