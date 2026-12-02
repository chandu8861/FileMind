import { test, expect } from '@playwright/test';

test.describe('FileMind App', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
    await page.waitForLoadState('networkidle');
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
    await expect(page.locator('').first()).toBeVisible();
    await page.click('button:has-text("Cancel")');
    await expect(page.locator('text=Add Watched Folder').first()).not.toBeVisible();
  });

  test('shows search bar with mode selector', async ({ page }) => {
    await expect(page.locator('').first()).toBeVisible();
    await expect(page.locator('select')).toBeVisible();
    await expect(page.locator('option[value="hybrid"]')).toBeVisible();
    await expect(page.locator('option[value="semantic"]')).toBeVisible();
    await expect(page.locator('option[value="keyword"]')).toBeVisible();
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
    await expect(page.locator('select')).toBeVisible();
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