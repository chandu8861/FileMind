import { test, expect } from './fixtures';

test.describe('FileMind App', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('loads and shows sidebar navigation', async ({ page }) => {
    await expect(page.locator('text=FileMind').first()).toBeVisible();
    await expect(page.locator('text=Watched Folders').first()).toBeVisible();
    await expect(page.locator('text=Smart Folders').first()).toBeVisible();
    await expect(page.locator('text=Storage Analyzer').first()).toBeVisible();
    await expect(page.locator('text=Duplicate Center').first()).toBeVisible();
    await expect(page.locator('text=Smart Import').first()).toBeVisible();
    await expect(page.locator('text=Action History').first()).toBeVisible();
    await expect(page.locator('text=Settings').first()).toBeVisible();
  });

  test('shows Watched Folders view by default', async ({ page }) => {
    await expect(page.locator('text=Watched Folders').first()).toBeVisible();
    await expect(page.locator('text=No watched folders yet').first()).toBeVisible();
    await expect(page.locator('button:has-text("Add Folder")')).toBeVisible();
  });

  test('navigates between views via sidebar', async ({ page }) => {
    await page.click('text=Storage Analyzer');
    await expect(page.locator('text=Storage Analyzer').first()).toBeVisible();
    await expect(page.locator('text=Total Size').first()).toBeVisible();

    await page.click('text=Duplicate Center');
    await expect(page.locator('text=Duplicate Center').first()).toBeVisible();

    await page.click('text=Smart Folders');
    await expect(page.locator('text=Smart Folders (Clusters)').first()).toBeVisible();

    await page.click('text=Action History');
    await expect(page.locator('text=Action History').first()).toBeVisible();

    await page.click('text=Settings');
    await expect(page.locator('text=Settings').first()).toBeVisible();
    await expect(page.locator('text=ML Pipeline').first()).toBeVisible();
  });

  test('opens Add Folder dialog', async ({ page }) => {
    await page.click('button:has-text("Add Folder")');
    await expect(page.locator('text=Add Watched Folder').first()).toBeVisible();
    await expect(page.locator('input[placeholder*="Documents"]').first()).toBeVisible();
    await page.click('button:has-text("Cancel")');
    await expect(page.locator('text=Add Watched Folder').first()).not.toBeVisible();
  });

  test('shows search bar with mode selector', async ({ page }) => {
    await expect(page.locator('input[placeholder*="Search files"]').first()).toBeVisible();
    // The header search-mode <select> is the first select in the DOM; its
    // <option>s are not individually "visible" while the select is closed, so
    // assert the select is visible and defaults to the hybrid mode.
    const modeSelect = page.locator('select').first();
    await expect(modeSelect).toBeVisible();
    await expect(modeSelect).toHaveValue('hybrid');
    await expect(modeSelect.locator('option[value="semantic"]')).toHaveCount(1);
    await expect(modeSelect.locator('option[value="keyword"]')).toHaveCount(1);
  });

  test('shows ML status in header', async ({ page }) => {
    await expect(page.locator('text=ML Not Initialized').first()).toBeVisible();
    await expect(page.locator('button:has-text("Initialize ML")')).toBeVisible();
    await expect(page.locator('button:has-text("Re-index")')).toBeVisible();
  });

  test('Settings view has ML Pipeline section', async ({ page }) => {
    await page.click('text=Settings');
    await expect(page.locator('text=ML Pipeline').first()).toBeVisible();
    await expect(page.locator('text=Model Profile').first()).toBeVisible();
    await expect(page.locator('select:has(option[value="pro"])')).toBeVisible();
    await expect(page.locator('text=Enable OCR').first()).toBeVisible();
    await expect(page.locator('text=Local LLM Endpoint').first()).toBeVisible();
    await expect(page.locator('text=Excluded Folders').first()).toBeVisible();
  });

  test('Settings view has excluded folders textarea', async ({ page }) => {
    await page.click('text=Settings');
    await expect(page.locator('textarea')).toBeVisible();
    await expect(page.locator('text=One folder pattern per line').first()).toBeVisible();
  });
});