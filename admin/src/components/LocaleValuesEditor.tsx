import React from 'react';
import { useTranslation } from 'react-i18next';
import { Field, FieldRow } from './ui/Field';
import styles from './LocaleValuesEditor.module.css';

export interface LocaleValue {
  name: string;
  /** Only with `withSlug` */
  slug?: string;
  description: string;
}

interface LocaleValuesEditorProps {
  /** The languages to translate into */
  locales: string[];
  values: Record<string, LocaleValue>;
  onChange: (locale: string, patch: Partial<LocaleValue>) => void;
  /** The name is a title (categories, the site) rather than a name (tags) */
  asTitle?: boolean;
  withSlug?: boolean;
  /** Shown when the default language's value is used instead */
  placeholders?: Partial<LocaleValue>;
  disabled?: boolean;
  hint?: string;
}

/** Name (or title), optional slug and description for each language to translate into */
export const LocaleValuesEditor: React.FC<LocaleValuesEditorProps> = ({
  locales,
  values,
  onChange,
  asTitle = false,
  withSlug = false,
  placeholders,
  disabled,
  hint,
}) => {
  const { t } = useTranslation();
  if (locales.length === 0) return null;
  return (
    <section className={styles.editor} aria-label={t('translations.title')}>
      <div className={styles.heading}>{t('translations.title')}</div>
      {hint && <p className={styles.hint}>{hint}</p>}
      {locales.map((locale) => {
        const value = values[locale] ?? { name: '', slug: '', description: '' };
        return (
          <fieldset key={locale} className={styles.language} lang={locale} disabled={disabled}>
            <legend>{locale}</legend>
            <FieldRow>
              <Field label={t(asTitle ? 'translations.titleLabel' : 'translations.nameLabel')}>
                <input
                  value={value.name}
                  maxLength={asTitle ? 200 : 50}
                  placeholder={placeholders?.name}
                  aria-label={t(asTitle ? 'translations.titleAria' : 'translations.nameAria', {
                    locale,
                  })}
                  onChange={(e) => onChange(locale, { name: e.target.value })}
                />
              </Field>
              {withSlug && (
                <Field label={t('translations.slugLabel')}>
                  <input
                    value={value.slug ?? ''}
                    placeholder={placeholders?.slug}
                    aria-label={t('translations.slugAria', { locale })}
                    onChange={(e) => onChange(locale, { slug: e.target.value })}
                  />
                </Field>
              )}
            </FieldRow>
            <Field label={t('translations.descriptionLabel')}>
              <input
                value={value.description}
                maxLength={500}
                placeholder={placeholders?.description}
                aria-label={t('translations.descriptionAria', { locale })}
                onChange={(e) => onChange(locale, { description: e.target.value })}
              />
            </Field>
          </fieldset>
        );
      })}
    </section>
  );
};
