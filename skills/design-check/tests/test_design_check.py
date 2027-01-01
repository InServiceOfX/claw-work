import contextlib
import io
import json
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts"))
import design_check as dc  # noqa: E402


def ids(src, ext=".html", kind=None):
    return {f["id"] for f in dc.check_source(src, ext) if kind in (None, f["kind"])}


def run(*argv):
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = dc.main(list(argv))
    return code, out.getvalue() + err.getvalue()


# rule -> (source that must trigger it, near miss that must not)
TELLS = {
    "cream-background": ("<style>body{background:#FDFBF7}</style>", "<style>body{background:#ffffff;color:#FDFBF7}</style>"),
    "purple-gradient": ("<style>a{background:linear-gradient(90deg,#7c3aed,#4f46e5)}</style>", "<style>a{background:linear-gradient(#0a5,#063)}</style>"),
    "frosted-glass": ("<style>a{backdrop-filter: blur(8px)}</style>", "<style>a{filter: blur(8px)}</style>"),
    "pulsing-dot": ('<i class="animate-ping"></i>', '<i class="animate-spin"></i>'),
    "glowing-lines": ("<svg><feGaussianBlur/></svg>", "<svg><path/></svg>"),
    "procedural-art": ("<canvas></canvas>", "<p>canvas bags</p>"),
    "bento-grid": ('<div class="bento"></div>', '<div class="grid"></div>'),
    "emoji-icon": ("<p>\U0001F680 Launch</p>", "<p>Launch</p>"),
    "sparkle-icon": ("<b>\u2726 AI notes</b>", "<b>AI notes</b>"),
    "italic-headline-word": ("<h1>Music at <em>your</em> speed</h1>", "<h1>Read <em>The Old Man and the Sea</em></h1>"),
    "em-dash": ("<p>Fast \u2014 and light</p>", "<p>Fast-paced, and light</p>"),
    "quiet": ("<p>It quietly works</p>", "<p>It quits</p>"),
    "no-x-no-y": ("<p>No clutter, no noise</p>", "<p>No refunds after 30 days</p>"),
    "two-word-sentences": ("<h1>Your agent. Our plumbing.</h1>", "<h1>Your agent runs on our plumbing.</h1>"),
    "unsourced-stat": ("<b>98%</b>", "<b>Room 98</b>"),
    "review-no-surname": ("<cite>Maya K.</cite>", "<cite>Maya Kowalski</cite>"),
    "placeholder-company": ("<b>Acme Co</b>", "<b>Acmeist poetry</b>"),
    "numbered-sections": ("<b>01</b><b>02</b>", "<b>01</b><b>July</b>"),
}


class Tells(unittest.TestCase):
    def test_each_rule_hits_and_near_miss_does_not(self):
        for rule, (bad, good) in TELLS.items():
            with self.subTest(rule=rule):
                self.assertIn(rule, ids(bad, kind="tell"))
                self.assertNotIn(rule, ids(good))

    def test_less_than_stat_in_escaped_html(self):
        self.assertIn("unsourced-stat", ids("<b>&lt;5s</b>"))

    def test_comments_and_scripts_are_not_visible_copy(self):
        self.assertEqual(ids("<!-- quiet \u2014 98% --><script>const a='quiet'; if(a>1 && b<2){}</script>"), set())
        self.assertEqual(ids("/* quiet */\n// no clutter, no noise\nconst f = (a) => a < 98;", ".tsx"), set())

    def test_jsx_copy_and_classes(self):
        self.assertEqual(ids('<h1 className="from-purple-500">No fuss, no noise</h1>', ".jsx"),
                         {"purple-gradient", "no-x-no-y"})

    def test_line_numbers_survive_blanking(self):
        f = dc.check_source("<!--\n\n-->\n<style>\n\n</style>\n<p>quiet</p>", ".html")
        self.assertEqual([x["line"] for x in f], [7])


class Craft(unittest.TestCase):
    def test_open_graph_only_for_whole_documents(self):
        self.assertIn("open-graph", ids("<head><title>x</title></head>"))
        self.assertNotIn("open-graph", ids("<section>x</section>"))
        self.assertNotIn("open-graph", ids('<head><meta property="og:title" content="x"><meta property="og:image" content="y"></head>'))

    def test_images(self):
        self.assertEqual(ids('<img src="a.jpg">'), {"layout-shift", "hidpi-image"})
        self.assertEqual(ids('<img src="a.jpg" srcset="b.jpg 2x" width="4" height="3">'), set())
        self.assertEqual(ids('<img src="a.svg" width="4" height="3">'), set())

    def test_affordance(self):
        self.assertIn("affordance", ids('<div onclick="go()">Go</div>'))
        self.assertNotIn("affordance", ids('<button onclick="go()">Go</button>'))
        self.assertIn("affordance", ids("<style>\n\na{outline:none}</style>"))
        self.assertIn("affordance", ids('<a style="outline: 0">x</a>'))
        self.assertNotIn("affordance", ids("<style>a{outline:none}a:focus-visible{outline:2px solid}</style>"))

    def test_music_notes_are_not_emoji(self):
        self.assertEqual(ids("<a>\u266b Listen</a>"), set())

    def test_semantic_tokens(self):
        raw = "".join(f".a{i}{{color:#12345{i}}}" for i in range(6))
        named = ":root{" + "".join(f"--role{i}:#12345{i};" for i in range(6)) + "}"
        self.assertIn("semantic-token", ids(raw, ".css"))
        self.assertNotIn("semantic-token", ids(named, ".css"))
        self.assertIn("semantic-token", ids(":root{--pink:#f31b5c}", ".css"))


class Cli(unittest.TestCase):
    SLOP = "<h1>No clutter, no noise</h1><p>It quietly works \u2014 98%</p>"  # four tells

    def write(self, text):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        p = pathlib.Path(d.name, "page.html")
        p.write_text(text, encoding="utf-8")
        return str(p)

    def test_density_decides_not_one_tell(self):
        self.assertEqual(run(self.write("<p>A quiet room</p>"))[0], 0)
        self.assertEqual(run(self.write(self.SLOP))[0], 1)

    def test_allow_drops_a_rule_the_brief_asked_for(self):
        code, out = run("--allow", "em-dash", "--json", self.write(self.SLOP))
        self.assertEqual(code, 0)
        self.assertNotIn("em-dash", json.loads(out)["distinct_tells"])

    def test_bad_input_is_not_a_pass(self):
        self.assertEqual(run("/no/such/path")[0], 2)
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(run(d)[0], 2)


if __name__ == "__main__":
    unittest.main()
