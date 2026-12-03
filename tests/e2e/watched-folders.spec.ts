import { test, expect } from './fixtures';

test.describe('Watched Folders', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
  });

  test('can add a watched folder', async ({ page }) => {
    await page.click('button:has-text("Add Folder")');
    await page.fill('input[placeholder*="Documents"]', 'C:\\TestFolder');
    await page.fill('input[placeholder="My Documents"]', 'Test Label');
    // Click the submit button in the dialog (last "Add Folder" button)
    await page.locator('button:has-text("Add Folder")').last().click();
    await expect(page.locator('text=Test Label').first()).toBeVisible();
    await expect(page.locator('text=C:\\TestFolder').first()).toBeVisible();
  });

  test('shows scan controls', async ({ page }) => {
    await expect(page.locator('button:has-text("Scan")')).toBeVisible();
    await expect(page.locator('button:has-text("Pause")')).toBeVisible();
    await expect(page.locator('button:has-text("Resume")')).toBeVisible();
  });

  test('can remove a watched folder', async ({ page }) => {
    await page.click('button:has-text("Add Folder")');
    await page.fill('input[placeholder*="Documents"]', 'C:\\TestFolder');
    await page.fill('input[placeholder="My Documents"]', 'Test Label');
    await page.locator('button:has-text("Add Folder")').last().click();
    
    await expect(page.locator('text=Test Label').first()).toBeVisible();
    
    await page.locator('div.rounded-lg').filter({ hasText: 'Test Label' }).locator('button').first().click();
    await expect(page.locator('text=Test Label').first()).not.toBeVisible();
  });
});