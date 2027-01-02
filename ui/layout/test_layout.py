#!/usr/bin/env python3
"""Layout tests in WebKitGTK, the engine the app draws with on Linux.

jsdom has no layout, and Chrome does not draw form controls the way WebKit
does, so these build the UI, open it in WebKitGTK and measure it. The Tauri
side is faked. Needs python3-gi, gir1.2-webkit2-4.1 and (with no display)
xvfb. Run with `npm run test:layout`. To share them out, as they are slow: build once,
then run parts side by side, each with LAYOUT_BUILT set to the folder of that build
and the tests to run (`npm run test:layout -- Layout.test_start_screen`).
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

UI = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

if not os.environ.get('LAYOUT_IN_XVFB') and shutil.which('xvfb-run'):
    os.environ['LAYOUT_IN_XVFB'] = '1'
    os.execvp('xvfb-run', ['xvfb-run', '-a', sys.executable, *sys.argv])

import gi

gi.require_version('Gtk', '3.0')
gi.require_version('WebKit2', '4.1')
from gi.repository import GLib, Gtk, WebKit2  # noqa: E402

# The window's default, a middling and its smallest size (src-tauri/tauri.conf.json).
SIZES = [(1920, 1000), (1180, 760), (800, 560)]

MOCK = """
localStorage.setItem('trainer', '%s');
localStorage.setItem('heart', 'strap');
localStorage.setItem('favouriteRoutes', '["Sunday Loop"]');
const ride = { file: 'a', started_unix_ms: 0, simulated: false, demo: false, trainer: 'KICKR',
  duration_s: 9000, distance_m: 60000, climbing_m: 900, average_power_w: 180,
  average_heart_rate_bpm: 140, zone_seconds: [600, 2400, 4200, 1500, 300], average_speed_mps: 6, max_speed_mps: 17, max_power_w: 900, weighted_power_w: 215, ftp_w: 240,
  average_cadence_rpm: 85, max_heart_rate_bpm: 175,
  line: [[-1, 51], [-1.02, 51.01], [-1.01, 51.03]], profile: [[0, 90], [900, 150], [2000, 110]],
  graph: Array.from({ length: 600 }, (_, i) => ({ time_s: i * 15, distance_m: i * 100, at: [-1 - i / 30000, 51 + i / 60000],
    height_m: 120 + 60 * Math.sin(i / 50), speed_mps: 7 - 3 * Math.cos(i / 50), power_w: i > 300 && i < 320 ? null : 180 + 60 * Math.sin(i / 9),
    cadence_rpm: 85 + 8 * Math.sin(i / 5), heart_rate_bpm: 130 + Math.round(25 * Math.sin(i / 70)) })) };
const route = { distance_m: 42000, climbing_m: 500, matched_pct: 90, line: ride.line,
  profile: ride.profile, own_m: 2300, own: [ride.line.slice(1)], to_start_m: 8400 };
window.__TAURI_INTERNALS__ = {
  transformCallback: () => 1,
  invoke: async (cmd) => cmd === 'app_info'
    ? { setup: { mass_kg: 95, radius_km: 10, home: { lat: 51, lon: -1, bearing_deg: 0 } },
        draft: null, has_area: true, feel_pct: 50, unfinished: [] }
    : { list_stretches: ['A Rather Long Name for a Lane Climb', 'High Street Sprint'].map((name, i) => ({
          name, kind: i ? 'sprint' : 'climb', length_m: 1490, gain_m: 60,
          efforts: [{ file: 'a', started_unix_ms: 1.79e12, time_s: 312 }] })),
        list_ridden: { rides: 3, pretend: true, start: [-1, 51], on: [ride.line], off: [], ridden_m: 84000, roads_m: 1210000,
          roads: { type: 'FeatureCollection', features: [{ type: 'Feature', properties: { id: 1, name: 'Lane', class: 'tertiary', rough: false }, geometry: { type: 'LineString', coordinates: ride.line } }] } },
        ride_ground: window.noMap ? null : { ground: null, track: [ride.graph.map((p) => p.at)],
          roads: { type: 'FeatureCollection', features: [{ type: 'Feature', properties: { id: 1, name: 'Lane', class: 'tertiary', rough: false }, geometry: { type: 'LineString', coordinates: ride.line } }] } },
        fitness: { threshold_bpm: 160, rides: Array.from({ length: 900 }, (_, i) => ({ file: `${i}`,
          started_unix_ms: Date.now() - (899 - i) * 2.7 * 864e5, duration_s: 3000 + 2000 * Math.sin(i * 7), distance_m: i > 300 && i < 380 ? null : 30000 + 15000 * Math.sin(i * 7),
          climbing_m: 300 + 250 * Math.sin(i * 3), outdoor: Math.sin(i / 20) > 0, load: 75 + 25 * Math.sin(i / 11) + 40 * Math.sin(i * 5),
          load_from: i > 600 ? 'power' : 'heart_rate', average_bpm: 138 + 6 * Math.sin(i / 30), highest_bpm: 168 + Math.round(12 * Math.sin(i * 11)), heart_s: 3000 })) },
        list_rides: [ride, { ...ride, file: 'b', simulated: true },
          ...Array.from({ length: 9 }, (_, i) => ({ ...ride, file: `${i}.fit`, started_unix_ms: -3e10 * (i + 1),
            imported: { kind: 'virtual', name: 'A Rather Long Name for a Ride With Everybody Through Several Villages', source: 'Garmin' } }))],
        left_off: { gone_m: 42300, left_m: 30100, started_unix_ms: 1.79e12 },
        import_look: { new: 2162, no_file: 1, first_unix_ms: 1.5e12, last_unix_ms: 1.79e12, here: 12, twice: 46, other: 224,
          failed: ['a_rather_long_name_for_a_file_without_any_spaces_in_it_from_some_device_or_other.fit: it is damaged'] }, ride_detail: ride, list_routes: ['Sunday Loop', 'A Rather Long Name for a Route Through Several Villages'].map((title, i) => ({
          name: title, title, distance_m: 42000, saved_unix_ms: 1.79e12, ready: !i,
          line: ride.line.map(([x, y]) => [x - i / 2, y - i / 5]) })),
        plan_landmarks: { landmarks: [{ name: 'Tea Pot', kind: 'cafe', at: [-1.05, 51] }], problem: null },
        plan_ground: { geojson: { type: 'FeatureCollection', features: [] }, missing: 0, problem: null },
        search_place: [{ name: 'A Rather Long Name for a Town, Somewhere, England', lat: 52.7, lon: -1.5 }],
        plan_map: { start: [-1, 51], roads: { type: 'FeatureCollection', features: [[[-1.1, 51], [-0.9, 51.02]], [[-1, 50.93], [-1, 51.08]]].map((coordinates) => ({
          type: 'Feature', properties: { id: 1, name: 'A Rather Long Name for a Lane', class: 'tertiary', rough: false }, geometry: { type: 'LineString', coordinates } })) } },
        make_routes: [1, 2].map(() => ({ name: '42 km Rolling Loop North West', gpx: '', preview: route, new_m: null, from_home_m: null })),
        backup_status: window.backup ? { ...window.backup } : { available: true, on: false, working: null, done: 0, total: 0,
          last_unix_ms: null, covers: null, simulated: false, share: true, arrived: 0, problem: null, urgent: false },
        home_now: { road: 'A Rather Long Name for a Lane', near: 'A Rather Long Name for a Village', position: [-1, 51], roads: { type: 'FeatureCollection', features: [[[-1.1, 51], [-0.9, 51.02]], [[-1, 50.93], [-1, 51.08]]].map((coordinates) => ({
          type: 'Feature', properties: { id: 1, name: 'A Rather Long Name for a Lane', class: 'tertiary', rough: false }, geometry: { type: 'LineString', coordinates } })) } },
        area_blocks: { total: 66, missing: 0, england: false },
        saved_areas: { home: [90.4, 30.6], areas: [
          { id: 'a', kind: 'home', away: [1, 0], bytes: 1.6e9, km2: 400, fetched_at: 1.79e9, on_map: true, routes: [], tiles: [[90, 30], [91, 30], [90, 31]] },
          { id: 'b', kind: 'away', away: [42, 45], bytes: 3e8, km2: 60, fetched_at: 1.79e9, on_map: false, routes: ['A Rather Long Name for a Route Through Several Villages'], tiles: [[97, 36]] },
          { id: 'c', kind: 'roads_only', away: [9, 180], bytes: 3e6, km2: 0, fetched_at: null, on_map: false, routes: [], tiles: [[92, 30]] }],
        england: { bytes: 1.7e9, fetched_at: 1767139200, whole: true } },
        add_route: { name: 'Loop', title: 'Loop', preview: route, map: window.offMap ? { total: 9, missing: 8 } : null } }[cmd] ?? null,
};
"""

# Every visible control, with the room it has and the room its longest text needs.
CONTROLS = """
(() => {
  const pen = document.createElement('canvas').getContext('2d')
  return [...document.querySelectorAll('select, input, button')].map((e) => {
    const r = e.getBoundingClientRect()
    const s = getComputedStyle(e)
    const px = (v) => parseFloat(v) || 0
    pen.font = `${s.fontWeight} ${s.fontSize} ${s.fontFamily}`
    const texts = e.tagName === 'SELECT' ? [...e.options].map((o) => o.text) : []
    return {
      tag: e.tagName.toLowerCase(), type: e.type, id: e.dataset.testid ?? null,
      text: e.textContent.trim(), appearance: s.appearance, font: px(s.fontSize),
      ending: s.textOverflow,
      left: r.left, right: r.right, top: r.top, bottom: r.bottom, width: r.width,
      room: e.clientWidth - px(s.paddingLeft) - px(s.paddingRight),
      need: Math.max(0, ...texts.map((t) => pen.measureText(t).width)),
      tall: e.clientHeight - px(s.paddingTop) - px(s.paddingBottom),
      overflows: e.tagName === 'BUTTON' && e.scrollWidth > e.clientWidth + 1,
    }
  })
})()
"""


class Page:
    def __init__(self, url, size, trainer):
        scripts = WebKit2.UserContentManager()
        scripts.add_script(WebKit2.UserScript(
            MOCK % trainer, WebKit2.UserContentInjectedFrames.ALL_FRAMES,
            WebKit2.UserScriptInjectionTime.START, None, None))
        self.view = WebKit2.WebView.new_with_user_content_manager(scripts)
        self.window = Gtk.OffscreenWindow()
        self.window.set_default_size(*size)
        self.window.add(self.view)
        self.window.show_all()
        self.view.load_uri(url)
        self.wait_for("document.querySelector('.start') && document.fonts.status === 'loaded'")

    def js(self, code):
        loop, out = GLib.MainLoop(), []

        def done(view, result):
            out.append(view.evaluate_javascript_finish(result).to_string())
            loop.quit()

        self.view.evaluate_javascript(f'JSON.stringify({code})', -1, None, None, None, done)
        loop.run()
        return None if out[0] == 'undefined' else json.loads(out[0])

    def pause(self, ms):
        loop = GLib.MainLoop()
        GLib.timeout_add(ms, loop.quit)
        loop.run()

    def wait_for(self, condition):
        for _ in range(100):
            self.pause(100)
            if self.js(f'!!({condition})'):
                self.pause(200)
                return
        raise AssertionError(f'timed out waiting for {condition}')

    def click(self, words, then):
        self.js("[...document.querySelectorAll('button')]"
                f".find((b) => b.textContent.includes({words!r})).click()")
        self.wait_for(f"document.querySelector({then!r})")

    def open_setup(self):
        self.js("[...document.querySelectorAll('button')]"
                ".find((b) => b.textContent.includes('Rider and Home')).click()")
        self.wait_for("document.querySelector('.form')")

    def controls(self):
        return self.js(CONTROLS)

    def sideways_scroll(self):
        return self.js("(() => { const m = document.querySelector('main');"
                       " return m.scrollWidth - m.clientWidth })()")

    def close(self):
        self.window.destroy()


class Layout(unittest.TestCase):
    url = ''

    def every_page(self, check):
        for size in SIZES:
            for trainer in ('kickr', 'sim'):
                with self.subTest(size=size, trainer=trainer):
                    page = Page(self.url, size, trainer)
                    try:
                        check(page)
                    finally:
                        page.close()

    def check_controls(self, page):
        for c in page.controls():
            name = f"{c['tag']} {c['id'] or c['text'][:30]}"
            if c['tag'] == 'select':
                # WebKitGTK's own menu list adds padding and clips the text.
                self.assertEqual(c['appearance'], 'none', name)
                if c['id'] == 'route-choice':
                    # Named by the rider, so any length: shortened with dots.
                    self.assertEqual(c['ending'], 'ellipsis', name)
                else:
                    self.assertGreaterEqual(c['room'], c['need'], f'{name}: text cut off sideways')
                self.assertGreaterEqual(c['tall'], c['font'] * 1.15, f'{name}: text cut off')
                self.assertLessEqual(c['font'], 16, f'{name}: text too large')
            self.assertFalse(c['overflows'], f'{name}: label does not fit')
        self.assertLessEqual(page.sideways_scroll(), 0, 'page scrolls sideways')

    def test_start_screen(self):
        def check(page):
            self.check_controls(page)
            # The settings share one column: same left edge, same width.
            made = ('terrain', 'shape')
            selects = [c for c in page.controls() if c['tag'] == 'select' and c['id'] not in made]
            self.assertEqual(len(selects), 4)
            self.assertEqual(len({round(c['left']) for c in selects}), 1)
            self.assertEqual(len({round(c['width']) for c in selects}), 1)

        self.every_page(check)

    def test_summary_screen(self):
        def check(page):
            page.click('Past Rides', '.rides li')
            self.check_controls(page)
            for ask in ('Delete All', 'Keep'):
                page.click(ask, '.rides li')
                self.check_controls(page)
            page.click('Import Rides', '[data-testid=import]')
            self.check_controls(page)
            page.click('Choose Files', '[data-testid=found]')
            page.js("(document.querySelector('.import details').open = true)")
            self.check_controls(page)
            # The list keeps a good part of the room.
            self.assertGreater(page.js("document.querySelector('.rides > ul').scrollHeight"), 100)
            page.click('Not Now', '.rides li')
            page.click('Climbs and Sprints', '[data-testid=stretches] li')
            self.check_controls(page)
            page.click('Roads Ridden', '[data-testid=ridden]')
            self.check_controls(page)
            page.js("[...document.querySelectorAll('.rides .buttons button')][0].click()")
            page.wait_for("document.querySelector('.rides li')")
            page.click('View', '.summary canvas')
            self.check_controls(page)
            # The map and five graphs have their room, one under the other.
            tall = "[...document.querySelectorAll('[data-testid=ride-map], .plot svg')].map((e) => {" \
                   " const r = e.getBoundingClientRect(); return [r.top, r.bottom, r.width] })"
            boxes = page.js(tall)
            self.assertEqual(len(boxes), 6)
            for above, below in zip(boxes, boxes[1:]):
                self.assertLess(above[1], below[0])
            self.assertGreater(min(b[2] for b in boxes), 300)
            # Without a map kept, the bare line.
            page.js('(window.noMap = true)')
            page.click('Done', '.rides li')
            page.click('View', '.summary .shape')
            self.check_controls(page)

        self.every_page(check)

    def test_fitness_screen(self):
        def check(page):
            page.click('Fitness', '[data-testid=standing] path')
            self.check_controls(page)
            # Every graph has its room, and its names and its marks stay on its card.
            fits = """[...document.querySelectorAll('.fitness .card')].map((card) => {
              const box = card.getBoundingClientRect()
              return { plots: [...card.querySelectorAll('.plot')].map((p) => p.getBoundingClientRect().width),
                out: [...card.querySelectorAll('.tick, .marks span, .labels span, .end')].filter((e) => {
                  const r = e.getBoundingClientRect()
                  return r.left < box.left || r.right > box.right || r.top < box.top || r.bottom > box.bottom
                }).map((e) => e.textContent) }
            })"""
            for span in ('Last 12 Months', 'All Time'):
                page.click(span, '[data-testid=split] .bar')
                self.check_controls(page)
                for card in page.js(fits):
                    self.assertEqual(card['out'], [])
                    self.assertGreater(min(card['plots'], default=999), 400)
            self.assertEqual(page.js("document.querySelectorAll('.fitness .plot').length"), 6)

        self.every_page(check)

    def test_route_preview(self):
        def check(page):
            page.click('Generate Route', '.preview')
            self.check_controls(page)
            self.assert_shape(page)
            page.click('Cancel', '.start')
            page.click('Import or Open a Route', '.routes .lit, .routes li')
            self.check_controls(page)
            self.assert_route_map(page)
            page.click('Rename', '.routes form')
            self.check_controls(page)
            page.click('Cancel', '.routes li')
            page.js("(() => { const t = new DataTransfer();"
                    " t.items.add(new File(['<gpx/>'], 'loop.gpx'));"
                    " const i = document.querySelector('input[type=file]'); i.files = t.files;"
                    " i.dispatchEvent(new Event('change', { bubbles: true })) })()")
            page.wait_for("document.querySelector('.preview')")
            self.check_controls(page)
            self.assert_shape(page)
            # One that needs a map of its own.
            page.click('Cancel', '.routes li')
            page.js("(() => { window.offMap = true; const t = new DataTransfer();"
                    " t.items.add(new File(['<gpx/>'], 'far.gpx'));"
                    " const i = document.querySelector('input[type=file]'); i.files = t.files;"
                    " i.dispatchEvent(new Event('change', { bubbles: true })) })()")
            page.wait_for("document.querySelector('.off')")
            self.check_controls(page)

        self.every_page(check)

    def test_places_to_pass(self):
        def check(page):
            page.click('Places to Pass', '.pins canvas')
            page.pause(500)
            # A click on the map puts a numbered place on the road.
            page.js("""(() => {
              const c = document.querySelector('.pins canvas'), b = c.getBoundingClientRect()
              const at = { clientX: b.left + b.width / 2, clientY: b.top + b.height / 2, bubbles: true }
              for (const kind of ['mousedown', 'mouseup', 'click']) c.dispatchEvent(new MouseEvent(kind, at))
            })()""")
            page.wait_for("document.querySelector('.pin') || document.querySelector('.pins .err')")
            self.assertEqual(page.js("document.querySelectorAll('.pin').length"), 1)
            self.assertEqual(page.js("document.querySelectorAll('.pins li').length"), 1)
            self.check_controls(page)
            page.js("(() => { const i = document.querySelector('[data-testid=pin-query]');"
                    " i.value = 'Town'; i.dispatchEvent(new Event('input', { bubbles: true })) })()")
            page.click('Search', '.found')
            page.click('A Rather Long', '.far')
            self.check_controls(page)
            page.click('Done', '.start')
            self.check_controls(page)

        self.every_page(check)

    def assert_route_map(self, page):
        # The map is all in the window, with the routes and some towns on it.
        page.wait_for("document.querySelector('.map text')")
        seen = page.js("""(() => {
          const box = document.querySelector('.map').getBoundingClientRect()
          const inside = [...document.querySelectorAll('.map .route')].map((r) => {
            const b = r.getBoundingClientRect()
            return b.left >= box.left && b.right <= box.right && b.top >= box.top && b.bottom <= box.bottom
          })
          return { inside, width: box.width, height: box.height, right: box.right,
            page: document.documentElement.scrollWidth, window: innerWidth }
        })()""")
        self.assertEqual(seen['inside'], [True, True])
        self.assertGreater(min(seen['width'], seen['height']), 200)
        self.assertLessEqual(max(seen['right'], seen['page']), seen['window'])

    def test_downloaded_maps(self):
        def check(page):
            page.click('Saved Maps', '.areas li')
            self.check_controls(page)
            self.assertGreater(page.js(
                "Math.min(...[...document.querySelectorAll('.areas rect')].map((r) =>"
                " r.getBoundingClientRect().width))"), 8)
            page.click('Delete', '.areas .danger')
            self.check_controls(page)

        self.every_page(check)

    def test_backup_screen(self):
        def check(page):
            page.click('Backup', '.backup [data-testid=turn-on]')
            self.check_controls(page)
            # On, at work and in trouble: the most it ever shows.
            page.js("(() => { window.backup = { available: true, on: true, working: 'restoring', done: 40,"
                    " total: 90, last_unix_ms: 1.79e12, covers: { rides: 2168, routes: 21 },"
                    " urgent: true, problem: { sign_in: true, offline: false,"
                    " said: 'Google wants you to sign in again.' } } })()")
            page.wait_for("document.querySelector('.backup progress')")
            self.check_controls(page)
            page.js("window.backup.working = null")
            page.wait_for("document.querySelector('[data-testid=backup-problem]')")
            page.click('Ride', '[data-testid=backup-trouble]')
            self.check_controls(page)

        self.every_page(check)

    def assert_shape(self, page):
        # The route and its profile are drawn, not collapsed to nothing.
        sizes = page.js("[...document.querySelectorAll('svg path:not(.own)')].map((p) =>"
                        " p.getBoundingClientRect().width)")
        self.assertEqual(len(sizes), 2)
        self.assertGreater(min(sizes), 50)

    def test_setup_screen(self):
        def check(page):
            page.open_setup()
            self.check_controls(page)
            # Each panel's title is inside it, not across its top edge.
            self.assertEqual(page.js(
                "[...document.querySelectorAll('.card')].map((c) =>"
                " c.querySelector('h2').getBoundingClientRect().top"
                " > c.getBoundingClientRect().top)"), [True, True])
            if page.js('innerWidth') > 1000:
                self.assertLessEqual(page.js(
                    "(() => { const m = document.querySelector('main');"
                    " return m.scrollHeight - m.clientHeight })()"), 0, 'setup has to be scrolled')
            controls = page.controls()
            by_id = {c['id']: c for c in controls if c['id']}
            save, cancel = by_id['save-changes'], by_id['cancel']
            # Save and Cancel are one row of actions under everything else.
            self.assertAlmostEqual(save['top'], cancel['top'], delta=1)
            self.assertGreater(save['left'], cancel['right'])
            for c in controls:
                if c['id'] not in ('save-changes', 'cancel'):
                    self.assertLessEqual(c['bottom'], save['top'], c['id'] or c['text'])

        self.every_page(check)


def main():
    # A fresh build in its own folder, so a running `tauri dev` is not touched.
    with tempfile.TemporaryDirectory() as out:
        built = os.environ.get('LAYOUT_BUILT')
        if not built:
            built = out
            subprocess.run(['npx', 'vite', 'build', '--outDir', out, '--logLevel', 'error'],
                           cwd=UI, check=True)
        # A separate process: a server thread here could free GTK objects.
        server = subprocess.Popen(
            [sys.executable, '-u', '-m', 'http.server', '0',
             '--bind', '127.0.0.1', '--directory', built],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        try:
            port = server.stdout.readline().split(' port ')[1].split()[0]
            Layout.url = f'http://127.0.0.1:{port}/'
            result = unittest.main(exit=False).result
        finally:
            server.terminate()
            server.wait()
    sys.exit(0 if result.wasSuccessful() else 1)


if __name__ == '__main__':
    main()
