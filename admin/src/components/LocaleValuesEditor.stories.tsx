import React, { useState } from 'react';
import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, userEvent, within } from 'storybook/test';
import { LocaleValuesEditor, type LocaleValue } from './LocaleValuesEditor';

const meta = {
  title: 'Content/LocaleValuesEditor',
  component: LocaleValuesEditor,
  args: { locales: ['en', 'fr'], values: {}, onChange: () => {} },
} satisfies Meta<typeof LocaleValuesEditor>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Holds the values the way the managers do */
const TagNamesDemo = (args: React.ComponentProps<typeof LocaleValuesEditor>) => {
  const [values, setValues] = useState<Record<string, LocaleValue>>({});
  return (
    <LocaleValuesEditor
      {...args}
      values={values}
      onChange={(locale, patch) =>
        setValues((prev) => ({
          ...prev,
          [locale]: { ...(prev[locale] ?? { name: '', description: '' }), ...patch },
        }))
      }
    />
  );
};

export const TagNames: Story = {
  render: (args) => <TagNamesDemo {...args} />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const name = canvas.getByRole('textbox', { name: /name \(en\)|名前 \(en\)/i });
    await userEvent.type(name, 'Languages');
    await expect(name).toHaveValue('Languages');
    await expect(canvas.getAllByRole('group')).toHaveLength(2);
  },
};

export const CategoryWithSlug: Story = {
  args: { asTitle: true, withSlug: true, locales: ['en'] },
};
