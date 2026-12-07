import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, waitFor, within } from 'storybook/test';
import { mockApi } from '../../.storybook/mockApi';
import type { ContentItem } from '../types';
import { CategoryManager } from './CategoryManager';

const categories: ContentItem[] = [
  {
    id: 'cat_1',
    content_type: 'category',
    title: 'Engineering',
    slug: 'engineering',
    status: 'published',
    blocks: [],
    rendered_html: '',
    created_at: '2026-10-01T00:00:00Z',
    updated_at: '2026-10-01T00:00:00Z',
  },
];
const meta = {
  title: 'Content/CategoryManager',
  component: CategoryManager,
  args: { categories, canCreate: true, onCreated: fn() },
} satisfies Meta<typeof CategoryManager>;
export default meta;
type Story = StoryObj<typeof meta>;
export const WithCategories: Story = {};
export const ReadOnly: Story = { args: { canCreate: false } };
export const Empty: Story = { args: { categories: [] } };

let posted: unknown;

export const CreatesACategory: Story = {
  beforeEach: () => {
    posted = undefined;
    return mockApi(
      (req) => {
        if (req.method !== 'POST') return undefined;
        posted = req.body;
        return { ...categories[0], id: 'cat_2', title: 'Release Notes', slug: 'release-notes' };
      },
      { delayMs: 0 }
    );
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const create = canvas.getByRole('button', { name: 'Create category' });
    const title = canvas.getByRole('textbox', { name: 'Category title' });
    const slug = canvas.getByRole('textbox', { name: 'Category slug' });

    await userEvent.click(create);
    await expect(canvas.getByText('Title and slug are required.')).toBeVisible();
    await userEvent.type(title, 'Engineering');
    await userEvent.click(create);
    await expect(canvas.getByText(/slug "engineering" already exists/)).toBeVisible();

    // The slug follows the title until it is edited
    await userEvent.clear(title);
    await userEvent.type(title, 'Release Notes!');
    await expect(slug).toHaveValue('release-notes');
    await userEvent.click(create);
    await waitFor(() => expect(args.onCreated).toHaveBeenCalled());
    await expect(posted).toMatchObject({
      title: 'Release Notes!',
      slug: 'release-notes',
      status: 'published',
    });
    await expect(title).toHaveValue('');
  },
};
