// @ts-check
const { test, expect } = require('@playwright/test');
const { startServer } = require('./harness');

test.describe('Tandem serve browser suite', () => {
  test('1. drag a card from Backlog to Ready; store updates and a second tab redraws via SSE', async ({ page, context }, testInfo) => {
    const srv = await startServer();
    try {
      const page2 = await context.newPage();
      await page.goto(`${srv.baseURL}/board`);
      await page2.goto(`${srv.baseURL}/board`);

      const backlogCol = page.locator('.board__column[data-status="backlog"]');
      const readyCol = page.locator('.board__column[data-status="ready"]');
      await expect(backlogCol.locator('.ticket-card')).toContainText('First card');
      await expect(page2.locator('.board__column[data-status="backlog"] .ticket-card')).toContainText('First card');

      await backlogCol.locator('.ticket-card').dragTo(readyCol);

      await expect(readyCol.locator('.ticket-card')).toContainText('First card');
      await expect(page2.locator('.board__column[data-status="ready"] .ticket-card')).toContainText('First card');

      const shown = JSON.parse(srv.cli(['ticket', 'show', '--id', srv.ticket.ref]));
      expect(shown.status).toBe('ready');

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('2. type in a note, wait for autosave, reload, the text is there', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      await page.goto(`${srv.baseURL}/notes?path=Index.md`);
      const editor = page.locator('[data-live]');
      await expect(editor).toBeVisible();

      const savePromise = page.waitForResponse((res) => res.url().includes('/notes/save') && res.status() === 200);
      await editor.click();
      await page.keyboard.press('End');
      await page.keyboard.type('\nAutosaved line here');
      await savePromise;

      await page.reload();
      await expect(page.locator('[data-live]')).toContainText('Autosaved line here');

      const noteOnDisk = { text: srv.readNote() };
      expect(noteOnDisk.text).toContain('Autosaved line here');

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('3. type in a note and navigate away immediately; the flush on leave saves it', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      await page.goto(`${srv.baseURL}/notes?path=Index.md`);
      const editor = page.locator('[data-live]');
      await expect(editor).toBeVisible();

      await editor.click();
      await page.keyboard.press('End');
      await page.keyboard.type('\nFlushed on leave');

      // Navigate away immediately inside the 1000ms debounce window.
      await page.locator('a.shell__tab[href^="/board"]').click();
      // The keepalive save outlives the page, so assert on the file, not the response.
      await expect.poll(() => srv.readNote()).toContain('Flushed on leave');
      await expect(page.locator('#board-root')).toBeVisible();

      await page.goto(`${srv.baseURL}/notes?path=Index.md`);
      await expect(page.locator('[data-live]')).toContainText('Flushed on leave');

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('4. edit a note in the browser after changing it on disk; conflict notice appears and Keep mine wins', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      await page.goto(`${srv.baseURL}/notes?path=Index.md`);
      const editor = page.locator('[data-live]');
      await expect(editor).toBeVisible();

      // Modify the note on disk behind the browser's back.
      srv.writeNote('# Welcome\nDisk change from outside\n');

      // Edit in the browser so the debounced save hits the stale baseline.
      await editor.click();
      await page.keyboard.press('End');
      await page.keyboard.type('\nBrowser change wins');

      const conflict = page.locator('.conflict');
      await expect(conflict).toBeVisible();
      await expect(conflict).toContainText('This note changed on disk');
      await expect(conflict).toContainText('Disk change from outside');

      await conflict.getByRole('button', { name: 'Keep mine' }).click();
      await expect(conflict).toBeHidden();
      await expect(page.locator('[data-live]')).toContainText('Browser change wins');

      const noteOnDisk = { text: srv.readNote() };
      expect(noteOnDisk.text).toContain('Browser change wins');
      expect(noteOnDisk.text).not.toContain('Disk change from outside');

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('5. open a ticket sheet, add a comment, the comment is in the log', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      await page.goto(`${srv.baseURL}/board`);
      await page.locator('.ticket-card', { hasText: 'First card' }).click();

      const sheet = page.locator('.sheet');
      await expect(sheet).toBeVisible();
      await expect(sheet).toContainText('Nothing in the log yet.');

      const editor = sheet.locator('[data-comment-live]');
      await expect(editor).toHaveAttribute('data-placeholder', 'Write a comment…');
      await editor.click();
      await page.keyboard.type('Verified from the browser suite');
      // Plain Enter is the editor's own: a new line, nothing posts.
      await page.keyboard.press('Enter');
      await expect(page.locator('.sheet__comment')).toHaveCount(0);
      await page.keyboard.type('second line');
      await page.keyboard.press('ControlOrMeta+Enter');

      await expect(page.locator('.sheet__comment')).toContainText('Verified from the browser suite');
      await expect(page.locator('.sheet__comment')).toContainText('second line');
      // The box is empty and focused after the post; the chord on it posts nothing.
      await expect(sheet.locator('[data-comment-live]')).toBeFocused();
      await page.keyboard.press('ControlOrMeta+Enter');
      await expect(page.locator('.sheet__comment')).toHaveCount(1);

      const comments = JSON.parse(srv.cli(['ticket', 'comment', 'list', '--id', srv.ticket.ref]));
      expect(comments.comments).toHaveLength(1);
      expect(comments.comments[0].body).toBe('Verified from the browser suite\nsecond line');

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('6. keyboard: the shortcuts the board documents move a card and open a ticket', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      await page.goto(`${srv.baseURL}/board`);
      const card = page.locator('.board__column[data-status="backlog"] .ticket-card');
      await card.focus();
      await expect(card).toBeFocused();

      // Alt+Right moves the focused card to the next column (On hold).
      await page.keyboard.press('Alt+ArrowRight');

      const movedCard = page.locator('.board__column[data-status="on-hold"] .ticket-card');
      await expect(movedCard).toContainText('First card');
      await expect(movedCard).toBeFocused();

      // Enter on the focused card opens its ticket sheet.
      await page.keyboard.press('Enter');
      await expect(page.locator('.sheet')).toBeVisible();
      await expect(page.locator('.sheet__handle')).toContainText(srv.ticket.ref);

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('7. no console error and no CSP violation on the board, a sheet and a note page', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      /** @type {string[]} */
      const consoleErrors = [];
      /** @type {string[]} */
      const pageErrors = [];
      /** @type {string[]} */
      const cspViolations = [];

      await page.exposeFunction('recordCspViolation', (detail) => {
        cspViolations.push(detail);
      });
      await page.addInitScript(() => {
        document.addEventListener('securitypolicyviolation', (e) => {
          // @ts-ignore
          window.recordCspViolation(`${e.violatedDirective}: ${e.blockedURI}`);
        });
      });

      page.on('console', (msg) => {
        if (msg.type() === 'error') {
          consoleErrors.push(msg.text());
        }
      });
      page.on('pageerror', (err) => {
        pageErrors.push(String(err));
      });

      await page.goto(`${srv.baseURL}/board`);
      await expect(page.locator('#board-root')).toBeVisible();

      await page.goto(`${srv.baseURL}/tickets/${srv.ticket.id}`);
      await expect(page.locator('.sheet')).toBeVisible();

      await page.goto(`${srv.baseURL}/notes?path=Index.md`);
      await expect(page.locator('#notes-root')).toBeVisible();
      await expect(page.locator('[data-live]')).toBeVisible();

      expect(consoleErrors).toEqual([]);
      expect(pageErrors).toEqual([]);
      expect(cspViolations).toEqual([]);

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('8. the project switcher is the Board\'s alone: Notes draws none, and Board, Notes, Board keeps the remembered project', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      srv.cli(['project', 'add', '--name', 'Other project with a long name that has to truncate']);
      srv.cli(['ticket', 'add', '--project', 'Other project with a long name that has to truncate', '--title', 'Other card']);
      const other = 'Other project with a long name that has to truncate';

      // A bare visit lands on the first project's board.
      await page.goto(`${srv.baseURL}/`);
      await expect(page).toHaveURL(/\/board\?project=Tandem$/);
      // The picker hides the native select and draws a ghost trigger.
      const switcher = page.locator('select.project-switch__select');
      const trigger = page.locator('.project-switch .picker__trigger');
      await expect(switcher).toHaveValue('Tandem');
      await expect(trigger).toHaveText('Tandem');
      await expect(page.locator('.ticket-card', { hasText: 'First card' })).toBeVisible();
      await expect(page.locator('.ticket-card', { hasText: 'Other card' })).toHaveCount(0);

      // Picking in the popover reloads the board for the other project.
      await trigger.click();
      await page.locator('.project-switch .picker__option', { hasText: 'Other project' }).click();
      await expect(page).toHaveURL(/\/board\?project=Other/);
      await expect(page.locator('.ticket-card', { hasText: 'Other card' })).toBeVisible();
      await expect(page.locator('.ticket-card', { hasText: 'First card' })).toHaveCount(0);
      await expect(page.locator('.shell__tab[aria-current="page"]')).toHaveText('Board');
      await expect(switcher).toHaveValue(other);
      await expect(trigger).toHaveText(other);
      // The long name is cut with an ellipsis, not grown.
      expect(await page.locator('.project-switch .picker__text').evaluate((n) => n.scrollWidth > n.clientWidth)).toBe(true);

      // Notes carries no project: a plain address, no switcher, the Notes tab current.
      await page.locator('.shell__tab', { hasText: 'Notes' }).click();
      await expect(page).toHaveURL(/\/notes(\?path=[^&]*)?$/);
      await expect(page.locator('[data-daily]')).toBeVisible();
      await expect(page.locator('.project-switch')).toHaveCount(0);
      await expect(page.locator('.shell__tab[aria-current="page"]')).toHaveText('Notes');
      await expect(page.locator('.focus')).toHaveCount(0);

      // The graph draws none either, and a stray `?project=` is ignored.
      await page.goto(`${srv.baseURL}/notes/graph?project=Tandem`);
      await expect(page.locator('.project-switch')).toHaveCount(0);
      await expect(page.locator('[data-graph-svg]')).toBeVisible();

      // Board again: the remembered project is as it was left.
      await page.locator('.shell__tab', { hasText: 'Board' }).click();
      await expect(page).toHaveURL(/\/board\?project=Other/);
      await expect(page.locator('select.project-switch__select')).toHaveValue(other);

      // A fresh visit to `/` reopens the board's remembered project, even
      // after a Notes visit.
      await page.goto(`${srv.baseURL}/notes`);
      await page.goto(`${srv.baseURL}/`);
      await expect(page).toHaveURL(/\/board\?project=Other/);

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('9. two label boxes checked while the board redraws are both kept, and focus lands on the last', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      srv.cli(['label', 'add', '--project', 'Tandem', '--name', 'api']);
      await page.goto(`${srv.baseURL}/board?project=Tandem`);

      // Hold every filter answer back so the second click lands mid-redraw.
      await page.route(/\/board\?.*label=/, async (route) => {
        await new Promise((resolve) => setTimeout(resolve, 600));
        await route.continue();
      });

      await page.locator('.filter-menu summary').click();
      const boxes = page.locator('.filter-menu input[name="label"]');
      await boxes.nth(0).check();
      await boxes.nth(1).check();

      await expect(page).toHaveURL(/label=.*label=/);
      const checked = page.locator('.filter-menu input[name="label"]:checked');
      await expect(checked).toHaveCount(2);
      await expect(page.locator('.filter-menu input[name="label"]').nth(1)).toBeFocused();

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('10. the label picker creates a label from the sheet by keyboard, and Escape closes only the picker', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      await page.goto(`${srv.baseURL}/tickets/${srv.ticket.id}`);
      const trigger = page.locator('.sheet .picker__trigger');
      await trigger.focus();
      await page.keyboard.press('Enter');
      const filter = page.locator('.sheet .picker__filter');
      await expect(filter).toBeFocused();

      // Escape closes the picker and leaves the sheet open.
      await page.keyboard.press('Escape');
      await expect(page.locator('.sheet .picker__panel')).toBeHidden();
      await expect(page.locator('.sheet')).toBeVisible();

      await page.keyboard.press('ArrowDown');
      await page.keyboard.type('fresh-label');
      await expect(page.locator('.sheet .picker__option--create')).toContainText('Create label "fresh-label"');
      const saved = page.waitForResponse((res) => res.url().includes('/field') && res.status() === 200);
      await page.keyboard.press('Enter');
      await saved;

      await expect(trigger).toContainText('fresh-label');
      await expect(page.locator('.sheet .picker__chip')).toHaveAttribute('data-tone', /\w+/);
      const shown = JSON.parse(srv.cli(['ticket', 'show', '--id', srv.ticket.ref]));
      expect(shown.label).toBe('fresh-label');

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });
  test('11. the sheet description is typed in place, autosaves, and Escape leaves it before it closes the sheet', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      await page.goto(`${srv.baseURL}/tickets/${srv.ticket.id}`);
      const sheet = page.locator('.sheet');
      await expect(sheet).toBeVisible();
      await expect(sheet.locator('[data-description-edit]')).toHaveCount(0);

      const live = sheet.locator('.sheet__description-live[data-live-ready]');
      await expect(live).toBeVisible();
      await expect(live).toHaveAttribute('contenteditable', 'plaintext-only');

      const saved = page.waitForResponse((res) => res.url().includes('/field') && res.status() === 200);
      await live.click();
      await page.keyboard.press('ControlOrMeta+a');
      await page.keyboard.type('Typed in place');
      await saved;
      await expect(sheet.locator('[data-save-state]')).toHaveText('All changes saved');
      const shown = JSON.parse(srv.cli(['ticket', 'show', '--id', srv.ticket.ref]));
      expect(shown.description).toBe('Typed in place');

      // The first Escape leaves the text and keeps the sheet; the second closes it.
      await page.keyboard.type(' more');
      await page.keyboard.press('Escape');
      await expect(sheet).toBeVisible();
      await expect(live).not.toBeFocused();
      await page.keyboard.press('Escape');
      await expect(page.locator('.sheet')).toHaveCount(0);

      const after = JSON.parse(srv.cli(['ticket', 'show', '--id', srv.ticket.ref]));
      expect(after.description).toBe('Typed in place more');

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('12. the address bar names the open note, reload keeps it, Back returns to the one before', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      srv.cli(['note', 'create', '--path', 'Second.md']);
      const openPath = () => new URL(page.url()).searchParams.get('path');
      await page.goto(`${srv.baseURL}/notes?path=Index.md`);
      await expect(page.locator('[data-live]')).toBeVisible();

      await page.locator('.tree__row[data-path="Second.md"] a.tree__label').click();
      await expect.poll(openPath).toBe('Second.md');

      await page.locator('[data-daily] button[type="submit"]').click();
      await expect.poll(openPath).toMatch(/^daily\/\d{4}-\d{2}-\d{2}\.md$/);
      const today = openPath();

      await page.reload();
      expect(openPath()).toBe(today);
      await expect(page.locator('.page-title')).toHaveValue(today.replace('daily/', '').replace('.md', ''));

      await page.goBack();
      await expect.poll(openPath).toBe('Second.md');
      await expect(page.locator('[data-live]')).toBeVisible();

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('13. the Labels page renames a label on Enter, the board and the notes folder follow, and a refused rename shows its reason until Escape', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      srv.cli(['label', 'add', '--project', 'Tandem', '--name', 'taken']);
      await page.goto(`${srv.baseURL}/board`);
      await expect(page.locator('.labels-menu')).toHaveCount(0);

      await page.locator('.theme-menu summary').click();
      await page.locator('.theme-menu a', { hasText: 'Labels' }).click();
      await expect(page).toHaveURL(/\/labels$/);

      const row = page.locator('[data-label-row][data-saved="ui"]');
      const field = row.locator('[data-label-name]');
      await expect(row.locator('[data-label-slot]')).toHaveText('1 ticket');

      // A refused rename keeps the typed text, shows the reason, and Escape restores.
      await field.fill('taken');
      await field.press('Enter');
      await expect(row.locator('[data-label-slot]')).toHaveText('Not saved');
      await expect(row.locator('[data-label-note]')).toHaveText('Not saved: A label named "taken" already exists. Escape puts back the saved name.');
      await expect(field).toHaveValue('taken');
      await field.press('Escape');
      await expect(field).toHaveValue('ui');
      await expect(row.locator('[data-label-slot]')).toHaveText('1 ticket');

      // A rename on Enter saves, and the notes folder moves.
      await field.fill('design');
      await field.press('Enter');
      const renamed = page.locator('[data-label-row][data-saved="design"]');
      await expect(renamed.locator('[data-label-slot]')).toHaveText('Saved');
      await expect.poll(() => require('node:fs').existsSync(require('node:path').join(srv.home, 'notes', 'projects', 'Tandem', 'design'))).toBe(true);

      await page.getByRole('link', { name: 'Back to the board' }).click();
      await expect(page.locator('.ticket-card__label').first()).toContainText('design');

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });
  test('14. the Labels page deletes a label only after a confirm that names the tickets and the folder; Cancel changes nothing', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      const folder = require('node:path').join(srv.home, 'notes', 'projects', 'Tandem', 'ui');
      await page.goto(`${srv.baseURL}/labels`);
      const row = page.locator('[data-label-row][data-saved="ui"]');
      await row.getByRole('link', { name: 'Delete label ui' }).click();
      await expect(page).toHaveURL(/\/labels\/ui\/delete$/);
      await expect(page.getByRole('heading', { name: 'Delete label "ui"?' })).toBeVisible();
      await expect(page.getByText('1 ticket in Tandem loses this label.')).toBeVisible();
      await expect(page.getByText('projects/Tandem/ui/')).toBeVisible();
      await expect(page.getByText('This cannot be undone.')).toBeVisible();
      await expect(page.getByRole('link', { name: 'Cancel' })).toBeFocused();

      await page.getByRole('link', { name: 'Cancel' }).click();
      await expect(page).toHaveURL(/\/labels$/);
      await expect(row).toHaveCount(1);

      await row.getByRole('link', { name: 'Delete label ui' }).click();
      await page.getByRole('button', { name: 'Delete label' }).click();
      await expect(page).toHaveURL(/\/labels\?notice=deleted$/);
      await expect(page.getByText('The label was deleted.')).toBeVisible();
      await expect(page.locator('[data-label-row][data-saved="ui"]')).toHaveCount(0);
      expect(require('node:fs').existsSync(folder)).toBe(true);

      await page.goto(`${srv.baseURL}/board`);
      await expect(page.locator('.ticket-card__label')).toHaveCount(0);

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('15. Today\'s note opens the same empty daily page whichever project the board holds, and a second press reopens it unchanged', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      srv.cli(['project', 'add', '--name', 'Second']);
      const fs = require('node:fs');
      const openPath = () => new URL(page.url()).searchParams.get('path');

      await page.goto(`${srv.baseURL}/board?project=Tandem`);
      await page.locator('.shell__tab', { hasText: 'Notes' }).click();
      await expect(page.locator('[data-daily]')).toBeVisible();
      await page.locator('[data-daily] button[type="submit"]').click();
      await expect.poll(openPath).toMatch(/^daily\/\d{4}-\d{2}-\d{2}\.md$/);
      const today = openPath();
      const file = require('node:path').join(srv.home, 'notes', today);
      expect(fs.readFileSync(file, 'utf8')).toBe('');
      await expect(page.locator('.banner:visible')).toHaveCount(0);

      // Change the project on the Board, come back, press again: same page, unchanged.
      await page.goto(`${srv.baseURL}/board?project=Second`);
      await page.locator('.shell__tab', { hasText: 'Notes' }).click();
      await page.locator('[data-daily] button[type="submit"]').click();
      await expect.poll(openPath).toBe(today);
      expect(fs.readFileSync(file, 'utf8')).toBe('');
      await expect(page.locator('.project-switch')).toHaveCount(0);

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('16. an owner link signs the browser in once: Sign in as owner lands on the board with no fragment, and the same link shows the expired message', async ({ page, browserName }, testInfo) => {
    // Playwright's WebKit build drops a `Secure` cookie over plain http, even at
    // localhost; the page then shows the cookie-not-kept warning instead.
    test.skip(browserName === 'webkit', 'WebKit on Linux does not keep a Secure cookie over http://localhost');
    const srv = await startServer({ token: true });
    try {
      const link = srv.ownerLink();
      await page.goto(link);
      await expect(page.getByRole('heading', { name: 'Sign in to Tandem' })).toBeVisible();
      const submit = page.getByRole('button', { name: 'Sign in as owner' });
      await expect(submit).toBeEnabled();
      await expect.poll(() => new URL(page.url()).hash).toBe('');

      await submit.click();
      await expect(page).toHaveURL(/\/board/);
      await expect(page.locator('.board__column[data-status="backlog"] .ticket-card')).toContainText('First card');
      await expect.poll(() => new URL(page.url()).hash).toBe('');

      // A second browser with the same link finds it spent.
      const other = await page.context().browser().newContext();
      const second = await other.newPage();
      await second.goto(link);
      await second.getByRole('button', { name: 'Sign in as owner' }).click();
      await expect(second.getByRole('alert')).toContainText('already used or has expired');
      await expect(second.getByRole('button', { name: 'Sign in as owner' })).toBeDisabled();
      await second.goto(`${srv.baseURL}/board`);
      await expect(second).toHaveURL(/\/login/);
      await other.close();

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('17. an empty editor shows one faint hint on focus, the caret sits before it, and the hint is never selected or copied', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      const before = (el, prop) => el.evaluate((node, p) => getComputedStyle(node, '::before')[p], prop);
      const caretOffset = (root) => root.evaluate((node) => {
        const sel = window.getSelection();
        const range = document.createRange();
        range.setStart(node, 0);
        range.setEnd(sel.anchorNode, sel.anchorOffset);
        return { collapsed: sel.isCollapsed, offset: range.toString().length };
      });

      // A note: nothing unfocused, the slash hint alone when focused.
      await page.goto(`${srv.baseURL}/notes?path=Index.md`);
      const note = page.locator('#notes-root [data-live][data-live-ready]');
      await expect(note).toBeVisible();
      await note.click();
      await page.keyboard.press('ControlOrMeta+a');
      await page.keyboard.press('Delete');
      await expect(note).toHaveClass(/lp--empty/);
      const hintLine = note.locator('.lp__line--hint');
      await expect(hintLine).toHaveCount(1);
      expect(await before(note, 'content')).toBe('none');
      expect(await before(hintLine, 'content')).toContain('Type / for commands');
      expect(await before(hintLine, 'userSelect')).toBe('none');
      expect(await caretOffset(note)).toEqual({ collapsed: true, offset: 0 });

      // Select-all and copy never carry the hint.
      await page.keyboard.press('ControlOrMeta+a');
      expect(await page.evaluate(() => window.getSelection().toString())).not.toContain('Type / for commands');

      // The first keystroke replaces the hint; the typed text is first on the line.
      await page.keyboard.type('a');
      await expect(hintLine).toHaveCount(0);
      expect((await note.textContent()).startsWith('a')).toBe(true);
      await page.keyboard.press('Backspace');
      await expect(hintLine).toHaveCount(1);

      // Unfocused and empty: no hint at all.
      await note.blur();
      expect(await before(hintLine, 'content')).toBe('none');
      expect(await before(note, 'content')).toBe('none');

      // The ticket description shows its placeholder unfocused, and the slash hint when focused.
      const bare = JSON.parse(srv.cli(['ticket', 'add', '--project', 'Tandem', '--title', 'No brief yet']));
      await page.goto(`${srv.baseURL}/tickets/${bare.id}`);
      const desc = page.locator('.sheet__description-live[data-live-ready]');
      await expect(desc).toBeVisible();
      await expect(desc).toHaveClass(/lp--empty/);
      expect(await before(desc, 'content')).toContain('Add a more detailed description');
      await desc.focus();
      expect(await before(desc, 'content')).toBe('none');
      await expect(desc.locator('.lp__line--hint')).toHaveCount(1);
      expect(await caretOffset(desc)).toEqual({ collapsed: true, offset: 0 });
      await page.keyboard.type('b');
      expect((await desc.textContent()).startsWith('b')).toBe(true);
      await page.keyboard.press('Backspace');

      // The hint colour is its own token and stays visible in every palette.
      const contrast = await desc.locator('.lp__line--hint').evaluate((node) => {
        const lum = (rgb) => {
          const c = rgb.match(/[\d.]+/g).slice(0, 3).map((v) => {
            const x = Number(v) / 255;
            return x <= 0.03928 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4);
          });
          return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        };
        const probe = document.createElement('span');
        document.body.appendChild(probe);
        const out = [];
        for (const style of ['neutral', 'tandem', 'nord', 'gruvbox', 'solarized', 'catppuccin']) {
          for (const theme of ['light', 'dark']) {
            document.documentElement.setAttribute('data-style', style);
            document.documentElement.setAttribute('data-theme', theme);
            const root = getComputedStyle(document.documentElement);
            probe.style.color = root.getPropertyValue('--ink-dim');
            const dim = getComputedStyle(probe).color;
            probe.style.color = root.getPropertyValue('--paper');
            const paper = getComputedStyle(probe).color;
            const hint = getComputedStyle(node, '::before').color;
            const [a, b] = [lum(hint), lum(paper)].sort((x, y) => y - x);
            out.push({ style, theme, same: hint === dim, ratio: (a + 0.05) / (b + 0.05) });
          }
        }
        probe.remove();
        return out;
      });
      expect(contrast).toHaveLength(12);
      for (const row of contrast) {
        expect(row.same, `${row.style} ${row.theme} hint differs from ink-dim`).toBe(false);
        expect(row.ratio, `${row.style} ${row.theme} hint contrast`).toBeGreaterThanOrEqual(1.8);
      }

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('20. the Notes panes resize by their edge, keep their width on a reload with no shift, hide with Ctrl+\\ and by snapping, and a grip restores its default', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      const url = `${srv.baseURL}/notes?path=Index.md`;
      await page.goto(url);
      const tree = page.locator('#notes-tree');
      const relations = page.locator('#relations');
      const treeGrip = page.locator('.pane-grip--tree');
      const relGrip = page.locator('.pane-grip--relations');
      const width = async (locator) => Math.round((await locator.boundingBox()).width);
      await expect(tree).toBeVisible();
      expect(await width(tree)).toBe(260);
      expect(await width(relations)).toBe(280);

      // Drag the tree's edge right: the tree widens.
      const hit = await treeGrip.locator('.pane-grip__hit').boundingBox();
      const y = hit.y + 200;
      await page.mouse.move(hit.x + 3, y);
      await page.mouse.down();
      for (let step = 1; step <= 6; step += 1) await page.mouse.move(hit.x + 3 + step * 15, y);
      await page.mouse.up();
      const dragged = await width(tree);
      expect(dragged).toBeGreaterThan(300);
      await expect(treeGrip).toHaveAttribute('aria-valuenow', String(dragged));

      // A reload draws the same width on the first paint, from the response.
      const response = await page.reload();
      expect(await response.text()).toContain(`--pane-w: ${dragged}px`);
      expect(await width(tree)).toBe(dragged);

      // Ctrl+\ hides the tree and shows the button; again brings it back.
      await page.locator('[data-live]').click();
      await page.keyboard.press('ControlOrMeta+\\');
      await expect(tree).toBeHidden();
      await expect(page.locator('[data-tree-show]')).toBeVisible();
      await page.reload();
      await expect(tree).toBeHidden();
      await page.locator('[data-tree-show]').click();
      await expect(tree).toBeVisible();
      expect(await width(tree)).toBe(dragged);

      // The Relations grip widens with ArrowLeft.
      await relGrip.focus();
      await page.keyboard.press('ArrowLeft');
      expect(await width(relations)).toBe(290);

      // Dragging far past the minimum hides the tree and keeps its width.
      const edge = await treeGrip.locator('.pane-grip__hit').boundingBox();
      await page.mouse.move(edge.x + 3, y);
      await page.mouse.down();
      for (let step = 1; step <= 12; step += 1) await page.mouse.move(Math.max(2, edge.x + 3 - step * 40), y);
      await expect(page.getByText('Release to hide').first()).toBeVisible();
      await page.mouse.up();
      await expect(tree).toBeHidden();
      await page.locator('[data-tree-show]').click();
      expect(await width(tree)).toBe(dragged);

      // Double-click restores each default.
      await treeGrip.locator('.pane-grip__hit').dblclick();
      expect(await width(tree)).toBe(260);
      await relGrip.locator('.pane-grip__hit').dblclick();
      expect(await width(relations)).toBe(280);

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('18. a member signs in with a key, makes a token from the Account create row, sees it listed, revokes it through the confirm, and sees the empty state', async ({ page, browserName }, testInfo) => {
    test.skip(browserName === 'webkit', 'WebKit on Linux does not keep a Secure cookie over http://localhost');
    const srv = await startServer({ token: true });
    try {
      // The owner signs in with the server token and adds a member.
      await page.goto(`${srv.baseURL}/login`);
      await page.getByLabel('Access token').fill(srv.token);
      await page.getByRole('button', { name: 'Sign in' }).click();
      await page.goto(`${srv.baseURL}/people`);
      await page.getByLabel('Name', { exact: true }).fill('root');
      await page.getByLabel('Role', { exact: true }).selectOption('admin');
      await page.getByRole('button', { name: 'Add person' }).click();
      await page.goto(`${srv.baseURL}/people`);
      await page.getByLabel('Name', { exact: true }).fill('ada');
      await page.getByRole('button', { name: 'Add person' }).click();
      const key = await page.locator('#people-key').inputValue();
      await page.getByRole('button', { name: 'Sign out' }).click();

      // The member signs in with the key and opens Account from the menu.
      await page.goto(`${srv.baseURL}/login`);
      await page.getByLabel('Access token').fill(key);
      await page.getByRole('button', { name: 'Sign in' }).click();
      await expect(page).toHaveURL(/\/board/);
      await page.locator('summary[aria-label="Appearance and style"]').click();
      await page.getByRole('link', { name: 'Account', exact: true }).click();
      await expect(page).toHaveURL(/\/account$/);
      await expect(page.getByRole('heading', { name: 'ada', level: 1 })).toBeVisible();
      await expect(page.getByText('Sign-in key', { exact: true })).toBeVisible();
      await expect(page.getByText('No tokens yet.')).toBeVisible();

      // New token opens the create row; Create shows the token once.
      await page.getByRole('link', { name: 'New token' }).click();
      await expect(page).toHaveURL(/\/account\?new/);
      await page.getByLabel('Token name').fill('Claude Code on my laptop');
      await page.getByRole('button', { name: 'Create' }).click();
      await expect(page.getByText('Copy it now. You will not see it again.')).toBeVisible();
      await page.getByRole('link', { name: 'Back to your account' }).click();
      await expect(page).toHaveURL(/\/account$/);
      await expect(page.locator('.account__token-name')).toHaveText('Claude Code on my laptop');
      await expect(page.getByText('No tokens yet.')).toHaveCount(0);

      // Revoke goes through the confirm and lands back on Account, empty again.
      await page.getByRole('link', { name: /^Revoke/ }).click();
      await expect(page.getByText('Tools using it stop working at once')).toBeVisible();
      await page.getByRole('button', { name: 'Revoke token' }).click();
      await expect(page).toHaveURL(/\/account\?notice=revoked/);
      await expect(page.getByRole('status').filter({ hasText: 'Token revoked.' })).toBeVisible();
      await expect(page.getByText('No tokens yet.')).toBeVisible();

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });
  test('19. a URL in a comment is a link that opens in a new tab, Cmd/Ctrl+click on a URL in the description opens it, and a javascript: link stays inert', async ({ page, context }, testInfo) => {
    const srv = await startServer();
    try {
      const text = 'See https://example.com/a and [docs](https://example.com/b) and [bad](javascript:alert(1))';
      srv.cli(['ticket', 'comment', 'add', '--id', srv.ticket.ref, '--body', text]);
      srv.cli(['ticket', 'set', '--id', srv.ticket.ref, '--description', text]);

      await page.goto(`${srv.baseURL}/board`);
      await page.locator('.ticket-card', { hasText: 'First card' }).click();
      const sheet = page.locator('.sheet');
      await expect(sheet).toBeVisible();

      // The comment: anchors for the good links, an inert span for the bad one.
      const comment = sheet.locator('.sheet__comment');
      const anchor = comment.locator('a.markdown__link', { hasText: 'https://example.com/a' });
      await expect(anchor).toHaveAttribute('href', 'https://example.com/a');
      await expect(anchor).toHaveAttribute('target', '_blank');
      await expect(anchor).toHaveAttribute('rel', 'noopener noreferrer');
      await expect(comment.locator('a.markdown__link')).toHaveCount(2);
      await expect(comment.locator('span.markdown__link', { hasText: 'bad' })).toHaveCount(1);
      await expect(comment.locator('a[href^="javascript"]')).toHaveCount(0);

      // The description: a plain click opens nothing, Cmd/Ctrl+click opens a popup.
      const live = sheet.locator('.sheet__description-live[data-live-ready]');
      await expect(live).toBeVisible();
      const url = live.locator('.lp__link[data-href="https://example.com/a"]');
      await context.route('https://example.com/**', (route) => route.fulfill({ body: 'ok', contentType: 'text/html' }));
      let opened = 0;
      context.on('page', () => { opened += 1; });
      await url.click();
      expect(opened).toBe(0);
      const popup = context.waitForEvent('page');
      await url.click({ modifiers: ['ControlOrMeta'] });
      const opener = await popup;
      await opener.waitForLoadState();
      expect(opener.url()).toBe('https://example.com/a');
      expect((await live.textContent()).trim()).toBe(text);

      // The bad link has no data-href and opens nothing.
      await expect(live.locator('.lp__link[data-href^="javascript"]')).toHaveCount(0);
      const before = context.pages().length;
      await live.locator('.lp__link', { hasText: 'bad' }).click({ modifiers: ['ControlOrMeta'] });
      await page.waitForTimeout(300);
      expect(context.pages().length).toBe(before);

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('21. /tag in the editor opens the link menu with no brackets typed, a pick writes [[Roadmap]], and the tag shows as a chip off the active line', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      srv.cli(['note', 'create', '--path', 'Roadmap.md']);
      await page.goto(`${srv.baseURL}/notes?path=Index.md`);
      const editor = page.locator('[data-live]');
      await expect(editor).toBeVisible();

      await editor.click();
      await page.keyboard.press('End');
      await page.keyboard.type('\nSee ');
      await page.keyboard.type('/tag');
      const slash = page.locator('#slash-menu');
      await expect(slash.locator('[aria-selected="true"]')).toContainText('Tag');
      await page.keyboard.press('Enter');

      // The slash menu gives way to the link menu, and `/tag` to `[[`.
      await expect(slash).toHaveCount(0);
      const links = page.locator('#link-menu');
      await expect(links).toBeVisible();
      await expect(editor).toContainText('See [[');
      await expect(editor).not.toContainText('/tag');

      await page.keyboard.type('Road');
      await expect(links.locator('[aria-selected="true"]')).toContainText('Roadmap');
      const savePromise = page.waitForResponse((res) => res.url().includes('/notes/save') && res.status() === 200);
      await page.keyboard.press('Enter');
      await expect(links).toHaveCount(0);
      await savePromise;
      expect(srv.readNote()).toContain('See [[Roadmap]]');

      // Off the line being edited, the tag is a chip with its brackets hidden.
      await page.keyboard.press('ArrowUp');
      const chip = editor.locator('.lp__wiki--follow', { hasText: 'Roadmap' });
      await expect(chip).toHaveCSS('border-radius', '999px');
      await expect(chip.locator('.lp__m').first()).toBeHidden();

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('22. the update notice shows from a cached newer release, dismisses in place, and stays gone after reload', async ({ page }, testInfo) => {
    const srv = await startServer({ updateCache: '999.0.0' });
    try {
      await page.goto(`${srv.baseURL}/board`);
      const chip = page.locator('.shell__header .update-chip');
      await expect(chip).toBeVisible();
      await expect(chip).toContainText('tandem 999.0.0 is available');
      await expect(chip).toContainText('Run: tandem update');
      await expect(chip).toHaveAttribute('title', /on the server, then restart tandem serve\.$/);
      await expect(chip.locator('a')).toHaveAttribute('href', /\/tag\/v999\.0\.0$/);
      await testInfo.attach('notice', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });

      // The dismiss swaps the chip out in place: no navigation.
      const dismissed = page.waitForResponse((res) => res.url().includes('/update-notice/dismiss') && res.status() === 200);
      await chip.getByRole('button', { name: 'Dismiss until the next release' }).click();
      await dismissed;
      await expect(chip).toHaveCount(0);
      expect(new URL(page.url()).pathname).toBe('/board');

      // The cookie keeps it gone on the first paint after a reload.
      await page.reload();
      await expect(page.locator('.board__column[data-status="backlog"] .ticket-card')).toContainText('First card');
      await expect(chip).toHaveCount(0);

      // Smoke: one write on the board.
      const backlogCol = page.locator('.board__column[data-status="backlog"]');
      const readyCol = page.locator('.board__column[data-status="ready"]');
      await backlogCol.locator('.ticket-card').dragTo(readyCol);
      await expect(readyCol.locator('.ticket-card')).toContainText('First card');
      expect(JSON.parse(srv.cli(['ticket', 'show', '--id', srv.ticket.ref])).status).toBe('ready');

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('24. the sign-in notice reads at AA on its banner in the tandem dark and light palettes', async ({ page }, testInfo) => {
    const srv = await startServer({ token: true });
    try {
      // The theme picker keeps its choice in localStorage; theme.js applies it on load.
      await page.goto(`${srv.baseURL}/login?notice=signed-out`);
      for (const theme of ['light', 'dark']) {
        await page.evaluate((appearance) => {
          localStorage.setItem('tandem.style', 'tandem');
          localStorage.setItem('tandem.appearance', appearance);
        }, theme);
        await page.reload();
        await expect(page.locator('html')).toHaveAttribute('data-style', 'tandem');
        await expect(page.locator('html')).toHaveAttribute('data-theme', theme);
        const notice = page.locator('.banner--notice');
        await expect(notice).toHaveText('You are signed out.');
        const ratio = await notice.evaluate((node) => {
          const lum = (rgb) => {
            const c = rgb.match(/[\d.]+/g).slice(0, 3).map((v) => {
              const x = Number(v) / 255;
              return x <= 0.03928 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4);
            });
            return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
          };
          const style = getComputedStyle(node);
          const [a, b] = [lum(style.color), lum(style.backgroundColor)].sort((x, y) => y - x);
          return (a + 0.05) / (b + 0.05);
        });
        expect(ratio, `tandem ${theme} notice contrast`).toBeGreaterThanOrEqual(4.5);
      }

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('23. notes tabs are one width, the close buttons line up, a long name is cut and carousels on hover, and many tabs scroll', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      const longName = 'A very long note title that cannot fit in one hundred and sixty pixels';
      const names = ['A', 'Medium note title', longName];
      for (const n of names) srv.cli(['note', 'create', '--path', `${n}.md`]);
      srv.cli(['note', 'create', '--path', 'docs/A.md']);
      for (const p of ['A.md', 'Medium note title.md', `${longName}.md`, 'docs/A.md']) {
        await page.goto(`${srv.baseURL}/notes?path=${encodeURIComponent(p)}`);
        await expect(page.locator('[data-live]')).toBeVisible();
      }

      const items = page.locator('.note-tabs__item');
      await expect(items).toHaveCount(4);
      const geometry = () => items.evaluateAll((els) => els.map((el) => {
        const box = el.getBoundingClientRect();
        const close = el.querySelector('.note-tabs__close').getBoundingClientRect();
        return { width: box.width, closeFromRight: box.right - close.right, closeLeft: close.left, closeRight: close.right };
      }));
      const before = await geometry();
      for (const g of before) {
        expect(g.width).toBe(160);
        expect(g.closeFromRight).toBe(before[0].closeFromRight);
      }

      // The long tab: full path in the tooltip, name cut, close button inside the item.
      const longItem = items.filter({ has: page.locator(`[title="${longName}.md"]`) });
      await expect(longItem.locator('.note-tabs__tab')).toHaveAttribute('title', `${longName}.md`);
      const cut = await longItem.locator('.note-tabs__name').evaluate((el) => el.scrollWidth > el.clientWidth);
      expect(cut).toBe(true);
      const inside = await longItem.evaluate((el) => {
        const box = el.getBoundingClientRect();
        const close = el.querySelector('.note-tabs__close').getBoundingClientRect();
        return close.left >= box.left && close.right <= box.right;
      });
      expect(inside).toBe(true);

      // Hover carousels the name text with motion allowed, and does not when reduced.
      const textLeft = () => longItem.locator('.note-tabs__name-text').evaluate((el) => el.getBoundingClientRect().left);
      await page.emulateMedia({ reducedMotion: 'no-preference' });
      await page.mouse.move(0, 0);
      const rest = await textLeft();
      await longItem.hover();
      await expect.poll(textLeft, { timeout: 5000 }).toBeLessThan(rest - 5);
      const closeHover = await longItem.locator('.note-tabs__close').evaluate((el) => el.getBoundingClientRect().left);
      expect(closeHover).toBe(before[2].closeLeft);
      await page.mouse.move(0, 0);
      await page.emulateMedia({ reducedMotion: 'reduce' });
      const reducedRest = await textLeft();
      await longItem.hover();
      await page.waitForTimeout(1200);
      expect(await textLeft()).toBe(reducedRest);
      await page.mouse.move(0, 0);

      // TAN-986: the folder of the tab that shares a name reads at AA selected, idle and hovered in all
      // twelve palette sets, and a hovered tab turns its name and folder to full ink.
      const docsItem = items.filter({ has: page.locator('.note-tabs__folder', { hasText: 'docs' }) });
      const aItem = items.filter({ has: page.locator('.note-tabs__tab[title="A.md"]') });
      const readings = () => page.evaluate(() => {
        const lum = (rgb) => {
          const c = rgb.match(/[\d.]+/g).slice(0, 3).map((v) => {
            const x = Number(v) / 255;
            return x <= 0.03928 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4);
          });
          return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        };
        const ratio = (fg, bg) => {
          const [a, b] = [lum(fg), lum(bg)].sort((x, y) => y - x);
          return (a + 0.05) / (b + 0.05);
        };
        const opaque = (el) => {
          for (let node = el; node; node = node.parentElement) {
            const bg = getComputedStyle(node).backgroundColor;
            if (bg !== 'transparent' && !/^rgba\(0, 0, 0, 0\)$/.test(bg)) return bg;
          }
          return 'rgb(255, 255, 255)';
        };
        const item = [...document.querySelectorAll('.note-tabs__item')]
          .find((el) => el.querySelector('.note-tabs__folder')?.textContent.trim() === 'docs');
        const folder = item.querySelector('.note-tabs__folder');
        const name = item.querySelector('.note-tabs__tab');
        const ground = opaque(item);
        return {
          folder: ratio(getComputedStyle(folder).color, ground),
          name: ratio(getComputedStyle(name).color, ground),
          folderColour: getComputedStyle(folder).color,
          nameColour: getComputedStyle(name).color,
        };
      });
      const checked = [];
      for (const style of ['neutral', 'tandem', 'nord', 'gruvbox', 'solarized', 'catppuccin']) {
        for (const theme of ['light', 'dark']) {
          await page.evaluate(([st, th]) => {
            document.documentElement.setAttribute('data-style', st);
            document.documentElement.setAttribute('data-theme', th);
          }, [style, theme]);
          const set = `${style} ${theme}`;
          // The htmx swap marks the tab after the click returns, and the pointer is still on it.
          await docsItem.locator('.note-tabs__tab').click();
          await expect(docsItem.locator('.note-tabs__tab')).toHaveAttribute('aria-selected', 'true');
          await page.mouse.move(0, 0);
          const selected = await readings();
          await aItem.locator('.note-tabs__tab').click();
          await expect(aItem.locator('.note-tabs__tab')).toHaveAttribute('aria-selected', 'true');
          await page.mouse.move(0, 0);
          const idle = await readings();
          await docsItem.hover();
          const hovered = await readings();
          await page.mouse.move(0, 0);
          checked.push({ set, selected, idle, hovered });
        }
      }
      await page.evaluate(() => {
        document.documentElement.removeAttribute('data-style');
        document.documentElement.removeAttribute('data-theme');
      });
      expect(checked).toHaveLength(12);
      for (const { set, selected, idle, hovered } of checked) {
        expect(selected.folder, `${set} selected folder`).toBeGreaterThanOrEqual(4.5);
        expect(idle.folder, `${set} idle folder`).toBeGreaterThanOrEqual(4.5);
        expect(hovered.folder, `${set} hovered folder`).toBeGreaterThanOrEqual(4.5);
        expect(hovered.name, `${set} hovered name`).toBeGreaterThanOrEqual(4.5);
        expect(hovered.folderColour, `${set} hovered folder is full ink`).toBe(hovered.nameColour);
      }
      await aItem.locator('.note-tabs__tab').click();

      // Close the first tab through its close button: the next close lands in its slot.
      const slot = before[0].closeLeft;
      await items.first().locator('.note-tabs__close').click();
      await expect(items).toHaveCount(3);
      const afterClose = await items.first().locator('.note-tabs__close').evaluate((el) => el.getBoundingClientRect().left);
      expect(afterClose).toBe(slot);

      // Many tabs: the strip scrolls and the tabs stay 160px.
      for (let i = 0; i < 12; i++) {
        const name = `Overflow note number ${i}`;
        srv.cli(['note', 'create', '--path', `${name}.md`]);
        await page.goto(`${srv.baseURL}/notes?path=${encodeURIComponent(name + '.md')}`);
        await expect(page.locator('[data-live]')).toBeVisible();
      }
      expect(await items.count()).toBeGreaterThan(10);
      const widths = await items.evaluateAll((els) => els.map((el) => el.getBoundingClientRect().width));
      expect(new Set(widths)).toEqual(new Set([160]));
      const scrolls = await page.locator('.note-tabs__list').evaluate((el) => el.scrollWidth > el.clientWidth);
      expect(scrolls).toBe(true);

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('26. quiet columns: no fill, a status underline at 3:1 in every palette, and an offset card shadow that is not clipped', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      for (let i = 0; i < 14; i++) {
        srv.cli(['ticket', 'add', '--project', 'Tandem', '--title', `Scroll filler ${i}`]);
      }
      srv.cli(['ticket', 'add', '--project', 'Tandem', '--title', 'rust/core/src/serve/static/tokens_css_pins_every_palette_value_here']);
      await page.goto(`${srv.baseURL}/board`);

      const column = page.locator('.board__column[data-status="backlog"]');
      const head = column.locator('.board__column-head');
      const card = column.locator('.ticket-card').first();

      for (const theme of ['light', 'dark']) {
        await page.evaluate((t) => document.documentElement.setAttribute('data-theme', t), theme);
        await expect(column).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
        await expect(head).toHaveCSS('border-bottom-width', '2px');
        await expect(head).toHaveCSS('border-bottom-style', 'solid');
        await expect(card).toHaveCSS('box-shadow', /3px 3px 0px 0px/);
        await testInfo.attach(`board-${theme}`, {
          body: await page.screenshot({ fullPage: true }),
          contentType: 'image/png',
        });
      }

      // Every column head underline is a 3:1 graphic on the page ground, in all 12 sets.
      const rows = await page.evaluate(() => {
        const lum = (rgb) => {
          const c = rgb.match(/[\d.]+/g).slice(0, 3).map((v) => {
            const x = Number(v) / 255;
            return x <= 0.03928 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4);
          });
          return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        };
        const out = [];
        for (const style of ['neutral', 'tandem', 'nord', 'gruvbox', 'solarized', 'catppuccin']) {
          for (const theme of ['light', 'dark']) {
            document.documentElement.setAttribute('data-style', style);
            document.documentElement.setAttribute('data-theme', theme);
            const ground = getComputedStyle(document.body).backgroundColor;
            for (const h of document.querySelectorAll('.board__column-head')) {
              const line = getComputedStyle(h).borderBottomColor;
              const [a, b] = [lum(line), lum(ground)].sort((x, y) => y - x);
              out.push({ set: `${style} ${theme} ${h.parentElement.dataset.status}`, ratio: (a + 0.05) / (b + 0.05), ground, head: getComputedStyle(h).backgroundColor });
            }
          }
        }
        return out;
      });
      expect(rows).toHaveLength(72);
      for (const row of rows) {
        expect(row.head, `${row.set} head matches the ground`).toBe(row.ground);
        expect(row.ratio, `${row.set} underline contrast`).toBeGreaterThanOrEqual(3);
      }

      // The column scrolls; the last card's shadow and a long title stay inside it.
      await page.setViewportSize({ width: 800, height: 600 });
      await column.evaluate((el) => { el.scrollTop = el.scrollHeight; });
      const fit = await column.evaluate((el) => {
        const box = el.getBoundingClientRect();
        const cards = el.querySelectorAll('.ticket-card');
        const last = cards[cards.length - 1].getBoundingClientRect();
        return {
          scrolls: el.scrollHeight > el.clientHeight,
          right: box.left + el.clientLeft + el.clientWidth - last.right,
          bottom: box.top + el.clientTop + el.clientHeight - last.bottom,
          overflow: [...cards].some((c) => c.scrollWidth > c.clientWidth),
        };
      });
      expect(fit.scrolls).toBe(true);
      expect(fit.right).toBeGreaterThanOrEqual(3);
      expect(fit.bottom).toBeGreaterThanOrEqual(3);
      expect(fit.overflow).toBe(false);

      // A focused card's ring (outline width plus offset) is whole on all four sides.
      for (const which of ['first', 'last']) {
        const focused = which === 'first' ? card : column.locator('.ticket-card').last();
        await focused.focus();
        await expect(focused).toHaveCSS('outline-style', 'solid');
        const ring = await focused.evaluate((el, which) => {
          el.scrollIntoView({ block: 'nearest' });
          const col = el.closest('.board__column');
          const style = getComputedStyle(el);
          const box = col.getBoundingClientRect();
          const rect = el.getBoundingClientRect();
          const head = col.querySelector('.board__column-head').getBoundingClientRect();
          return {
            extent: parseFloat(style.outlineWidth) + parseFloat(style.outlineOffset),
            left: rect.left - (box.left + col.clientLeft),
            right: box.left + col.clientLeft + col.clientWidth - rect.right,
            top: rect.top - (which === 'first' ? head.bottom : box.top),
            bottom: box.top + col.clientTop + col.clientHeight - rect.bottom,
          };
        }, which);
        for (const side of ['left', 'right', 'top', 'bottom']) {
          expect(ring[side], `${which} card ring, ${side}`).toBeGreaterThanOrEqual(ring.extent);
        }
      }

      // The header and filter controls still show hover and open on the board ground.
      await page.setViewportSize({ width: 1280, height: 720 });
      for (const selector of ['.project-switch .picker__trigger', '.filter-menu > .menu__button', '.theme-menu > .menu__button']) {
        await page.reload();
        const ground = await page.evaluate(() => getComputedStyle(document.body).backgroundColor);
        const control = page.locator(selector);
        await control.hover();
        await expect(control, `${selector} hover`).not.toHaveCSS('background-color', ground);
        await control.click();
        await page.mouse.move(0, 0);
        await expect(control, `${selector} open`).not.toHaveCSS('background-color', ground);
        await expect(control, `${selector} open`).not.toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
        await page.keyboard.press('Escape');
      }
      const hoverFills = await page.evaluate(() => {
        const out = [];
        for (const style of ['neutral', 'tandem', 'nord', 'gruvbox', 'solarized', 'catppuccin']) {
          for (const theme of ['light', 'dark']) {
            document.documentElement.setAttribute('data-style', style);
            document.documentElement.setAttribute('data-theme', theme);
            const tokens = getComputedStyle(document.documentElement);
            out.push({ set: `${style} ${theme}`, fill: tokens.getPropertyValue('--sand').trim(), ground: tokens.getPropertyValue('--parchment').trim() });
          }
        }
        return out;
      });
      for (const row of hoverFills) {
        expect(row.fill, `${row.set} hover fill differs from the ground`).not.toBe(row.ground);
      }

      // Hover and selection darken the border and keep the shadow.
      const resting = await card.evaluate((el) => getComputedStyle(el).borderTopColor);
      await card.hover();
      await expect(card).not.toHaveCSS('border-top-color', resting);
      await expect(card).toHaveCSS('box-shadow', /3px 3px 0px 0px/);
      // `?selected=` is how the board draws one card as current.
      await page.mouse.move(0, 0);
      await page.goto(`${srv.baseURL}/board?selected=${srv.ticket.id}`);
      const current = page.locator('.ticket-card[aria-current="true"]');
      await expect(current).toHaveCount(1);
      await expect(current).not.toHaveCSS('border-top-color', resting);
      await expect(current).toHaveCSS('box-shadow', /3px 3px 0px 0px/);

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('27. card wording: Needs you chip, waits on line with a lock, no "@" on agent names', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      const add = (title, extra = []) =>
        JSON.parse(srv.cli(['ticket', 'add', '--project', 'Tandem', '--title', title, ...extra]));
      add('Wants the human', ['--assignee', 'human']);
      add('Agent owned', ['--assignee', 'builder']);
      const blocker = add('The blocker');
      const waiting = add('Waiting card');
      srv.cli(['ticket', 'block', '--id', waiting.ref, '--on', blocker.ref]);
      await page.goto(`${srv.baseURL}/board`);

      const chip = page.locator('.ticket-card__assignee--human');
      await expect(chip).toHaveText('Needs you');
      await expect(page.locator('.ticket-card', { hasText: 'Agent owned' })).toContainText('builder');
      await expect(page.locator('.ticket-card', { hasText: 'Agent owned' })).not.toContainText('@');

      const line = page.locator('.ticket-card', { hasText: 'Waiting card' }).locator('.ticket-card__blocked');
      await expect(line).toHaveText(`waits on ${blocker.ref}`);
      await expect(line.locator('svg[aria-hidden="true"]')).toHaveCount(1);
      await expect(line).toHaveCSS('font-weight', '400');
      await expect(line).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });

  test('28. Done column: six compact rows, Show N more survives a store change, a dragged row becomes a full card', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      const add = (title) =>
        JSON.parse(srv.cli(['ticket', 'add', '--project', 'Tandem', '--title', title]));
      for (let n = 1; n <= 8; n += 1) {
        const ticket = add(`Shipped ${n}`);
        srv.cli(['ticket', 'complete', '--id', ticket.ref]);
      }
      await page.goto(`${srv.baseURL}/board`);
      const done = page.locator('.board__column[data-status="done"]');
      await expect(done.locator('.ticket-card--compact')).toHaveCount(6);
      await expect(done.locator('.board__column-count')).toHaveText('8');
      const more = done.locator('.board__more');
      await expect(more).toHaveText('Show 2 more');
      await more.click();
      await expect(done.locator('.ticket-card--compact')).toHaveCount(8);
      await expect(done.locator('.board__more')).toHaveText('Show fewer');
      await expect(page).toHaveURL(/done=all/);

      // A store change redraws the root and the expanded state holds.
      add('Another card');
      await expect(page.locator('.ticket-card', { hasText: 'Another card' })).toBeVisible();
      await expect(done.locator('.ticket-card--compact')).toHaveCount(8);

      // A compact row dragged back to Ready is a full card there.
      const ready = page.locator('.board__column[data-status="ready"]');
      await done.locator('.ticket-card--compact').first().dragTo(ready);
      const moved = ready.locator('.ticket-card:not(.ticket-card--compact)', { hasText: /Shipped/ });
      await expect(moved).toHaveCount(1);
      await expect(moved.locator('.ticket-card__footer')).toBeVisible();

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
    } finally {
      await srv.stop();
    }
  });
  // TAN-959: a delete, replacement, copy or cut across a line break keeps the
  // markers the browser would have dropped with the hidden spans.
  const mac = process.platform === 'darwin';
  const HOME = mac ? 'Meta+ArrowLeft' : 'Home';
  const END = mac ? 'Meta+ArrowRight' : 'End';
  const TOP = mac ? 'Meta+ArrowUp' : 'Control+Home';
  const wordBack = process.platform === 'darwin' ? 'Alt+Backspace' : 'Control+Backspace';
  const markerCases = [
    ['29.1 Backspace joins a line onto a link at the end of the one above', 'see [docs](https://x.test/p)\nnext', ['ArrowDown', HOME, 'Backspace'], 'see [docs](https://x.test/p)next'],
    ['29.2 Backspace joins a line onto bold at the end of the one above', 'a **bold**\nnext', ['ArrowDown', HOME, 'Backspace'], 'a **bold**next'],
    ['29.3 Delete joins a link at the start of the next line', 'plain\n[docs](https://x.test/p) tail', [END, 'Delete'], 'plain[docs](https://x.test/p) tail'],
    ['29.4 Delete joins inline code at the start of the next line', 'plain\n`code` tail', [END, 'Delete'], 'plain`code` tail'],
    ['29.5 word delete after an indent removes only the indent', 'see [docs](https://x.test/p)\n  next', ['ArrowDown', HOME, 'ArrowRight', 'ArrowRight', wordBack], 'see [docs](https://x.test/p)\nnext'],
    ['29.6 typing over a selection across a line break keeps the markers', 'a **bold**\nnext line', [END, 'Shift+ArrowRight', 'Shift+ArrowRight', 'Shift+ArrowRight', 'X'], 'a **bold**Xxt line'],
    ['29.7 Delete over a selection that spans markers removes exactly the selection', 'a **bold**\nnext line', [END, 'Shift+ArrowRight', 'Shift+ArrowRight', 'Delete'], 'a **bold**ext line'],
    ['29.9 Backspace keeps a marker in the middle of the line above', 'a **bold** b\nnext', ['ArrowDown', HOME, 'Backspace'], 'a **bold** bnext'],
    ['29.10 Backspace after a heading keeps its marker', '## Title\nnext', ['ArrowDown', HOME, 'Backspace'], '## Titlenext'],
    ['29.11 Backspace deletes an emoji as one character', 'a\u{1F600}\nnext', [END, 'Backspace'], 'a\nnext'],
  ];
  for (const [title, before, keys, after] of markerCases) {
    test(title, async ({ page }, testInfo) => {
      const srv = await startServer();
      try {
        srv.writeNote(before + '\n');
        await page.goto(`${srv.baseURL}/notes?path=Index.md`);
        const note = page.locator('#notes-root [data-live][data-live-ready]');
        await expect(note).toBeVisible();
        await note.click();
        await page.keyboard.press(TOP);
        await page.waitForTimeout(60);
        for (const key of keys) {
          if (key.length === 1) await page.keyboard.type(key);
          else await page.keyboard.press(key);
          // Let the editor redraw its active line before the next key.
          await page.waitForTimeout(60);
        }
        await expect.poll(() => srv.readNote().replace(/\n$/, ''), { timeout: 10000 }).toBe(after);
        if (title.startsWith('29.1 ')) {
          // Undo is its own step and brings the markers back.
          await page.keyboard.press('ControlOrMeta+z');
          await expect.poll(() => srv.readNote().replace(/\n$/, ''), { timeout: 10000 }).toBe(before);
        }
        await testInfo.attach('end-state', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' });
      } finally {
        await srv.stop();
      }
    });
  }

  test('29.8 copy and cut carry the markdown, hidden markers included', async ({ page, browserName }, testInfo) => {
    // Firefox hands a script-made DataTransfer back empty, so the synthetic copy cannot be read there.
    test.skip(browserName === 'firefox', 'a synthetic ClipboardEvent keeps no data in Firefox');
    const srv = await startServer();
    try {
      srv.writeNote('see [docs](https://x.test/p)\nnext\n');
      await page.goto(`${srv.baseURL}/notes?path=Index.md`);
      const note = page.locator('#notes-root [data-live][data-live-ready]');
      await expect(note).toBeVisible();
      await note.click();
      await page.keyboard.press(TOP);
      // Select-all spans the hidden markers of the first line too.
      await page.keyboard.press('ControlOrMeta+a');
      const copied = await note.evaluate((node) => {
        const data = new DataTransfer();
        node.dispatchEvent(new ClipboardEvent('copy', { clipboardData: data, bubbles: true, cancelable: true }));
        return data.getData('text/plain');
      });
      expect(copied).toBe('see [docs](https://x.test/p)\nnext');
      const cut = await note.evaluate((node) => {
        const data = new DataTransfer();
        node.dispatchEvent(new ClipboardEvent('cut', { clipboardData: data, bubbles: true, cancelable: true }));
        return data.getData('text/plain');
      });
      expect(cut).toBe('see [docs](https://x.test/p)\nnext');
      await expect.poll(() => srv.readNote().trim(), { timeout: 10000 }).toBe('');
      await testInfo.attach('end-state', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' });
    } finally {
      await srv.stop();
    }
  });

  test('29.12 a keydown with keyCode 229 gets no Enter handling, and a replacement at a bare caret is the browser\'s', async ({ page }) => {
    const srv = await startServer();
    try {
      srv.writeNote('teh\n');
      await page.goto(`${srv.baseURL}/notes?path=Index.md`);
      const note = page.locator('#notes-root [data-live][data-live-ready]');
      await expect(note).toBeVisible();
      await note.click();
      await page.keyboard.press(TOP);
      await page.waitForTimeout(60);
      await page.keyboard.press(END);
      const seen = await note.evaluate((node) => {
        const enter = new KeyboardEvent('keydown', { key: 'Enter', keyCode: 229, bubbles: true, cancelable: true });
        node.dispatchEvent(enter);
        const swap = new InputEvent('beforeinput', { inputType: 'insertReplacementText', data: 'the', bubbles: true, cancelable: true });
        node.dispatchEvent(swap);
        return { enter: enter.defaultPrevented, swap: swap.defaultPrevented };
      });
      expect(seen).toEqual({ enter: false, swap: false });
      await page.waitForTimeout(800);
      expect(srv.readNote()).toBe('teh\n');
    } finally {
      await srv.stop();
    }
  });

  test('30. searching a ticket ref finds the card; a hidden ref draws the Open link to its sheet', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      const ref = srv.ticket.ref;
      await page.goto(`${srv.baseURL}/board`);
      const search = page.locator('input.search__input');
      await search.fill(ref.toLowerCase());
      await search.press('Enter');
      await expect(page.locator('.ticket-card')).toContainText('First card');

      // A label filter the ticket does not have hides it: the hint and the link.
      srv.cli(['label', 'add', '--project', 'Tandem', '--name', 'other']);
      await page.goto(`${srv.baseURL}/board?project=Tandem&label=other&text=${encodeURIComponent(ref)}`);
      await expect(page.locator('.empty__title')).toHaveText(`${ref} is not in this view`);
      const link = page.getByRole('link', { name: `Open ${ref}` });
      await expect(link).toBeVisible();
      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
      await link.focus();
      await page.keyboard.press('Enter');
      await expect(page).toHaveURL(new RegExp(`/tickets/${ref}`));
      await expect(page.locator('body')).toContainText('First card');
    } finally {
      await srv.stop();
    }
  });

  test('31. a refused save in the sheet shows its reason with a single full stop', async ({ page }, testInfo) => {
    const srv = await startServer();
    try {
      await page.goto(`${srv.baseURL}/tickets/${srv.ticket.id}`);
      const sheet = page.locator('.sheet');
      await expect(sheet).toBeVisible();
      const note = sheet.locator('[data-field-note="title"]');
      const before = JSON.parse(srv.cli(['ticket', 'show', '--id', srv.ticket.ref])).title;

      // The server refuses an empty title; its reason ends in a full stop, and the note adds one.
      await sheet.locator('.sheet__title').fill('');
      await sheet.locator('.sheet__title').blur();
      await expect(note).toHaveText('Not saved: Title is empty. Provide a non-empty ticket title and try again. Retry');
      const kept = JSON.parse(srv.cli(['ticket', 'show', '--id', srv.ticket.ref])).title;
      expect(kept).toBe(before);

      // The script's own reason has no stop, and the note still ends with one.
      await page.route(/\/tickets\/.*\/field/, (route) => route.abort());
      await sheet.locator('.sheet__title').fill('Retitled');
      await sheet.locator('.sheet__title').blur();
      await expect(note).toHaveText('Not saved: the server did not answer. Retry');
      await note.getByRole('button', { name: 'Retry' }).click();
      await expect(note).toHaveText('Not saved: the server did not answer. Retry');

      await testInfo.attach('end-state', {
        body: await page.screenshot({ fullPage: true }),
        contentType: 'image/png',
      });
      await page.unroute(/\/tickets\/.*\/field/);
    } finally {
      await srv.stop();
    }
  });
});
