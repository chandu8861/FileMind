import { test, expect } from './fixtures';

test.describe('Watched Folders', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
    // Wait for the page to fully load
    await page.waitForLoadState('networkidle');
  });

  test('can open directory picker via Add Folder button', async ({ page }) => {
    // Add Folder section is expanded by default - wait for the button to be visible
    await expect(page.locator('button:has-text("Browse & Select Folder")')).toBeVisible({ timeout: 10000 });
    // Click the "Browse & Select Folder" button to open the directory picker modal
    await page.locator('button:has-text("Browse & Select Folder")').click();
    // Wait for the modal to appear - use the heading selector
    await expect(page.locator('h3:has-text("Select Folder")')).toBeVisible({ timeout: 10000 });
    // Close the modal by clicking the X button
    await page.locator('button[aria-label="Close"]').click();
    // Wait for modal to close
    await expect(page.locator('h3:has-text("Select Folder")')).not.toBeVisible({ timeout: 5000 });
  });

  test('shows scan controls', async ({ page }) => {
    await expect(page.locator('button:has-text("Scan All")')).toBeVisible();
    await expect(page.locator('button:has-text("Pause")')).toBeVisible();
    await expect(page.locator('button:has-text("Resume")')).toBeVisible();
  });

  test('can remove a watched folder', async ({ page }) => {
    // Add via directory picker first - use Quick Access section which has mock folders
    // Expand Quick Access if not already expanded
    await page.locator('h3:has-text("Quick Access") button').click();
    // Find a "Watch & Index" button in Quick Access and click it
    await expect(page.locator('button:has-text("Watch & Index")').first()).toBeVisible({ timeout: 10000 });
    await page.locator('button:has-text("Watch & Index")').first().click();
    // Wait for folder to be added
    await page.waitForTimeout(2000);
    
    // Find the remove button for the added folder (Desktop, the first Quick Access item) and click it
    await expect(page.locator('[data-testid="watched-folder-item"]').first()).toBeVisible({ timeout: 5000 });
    await page.locator('[data-testid="watched-folder-item"]').first().locator('button[aria-label="Remove folder"]').click();
    await expect(page.locator('[data-testid="watched-folder-item"]')).toHaveCount(0, { timeout: 5000 });
  });
});