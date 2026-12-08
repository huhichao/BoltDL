import { defineConfig } from 'wxt';

export default defineConfig({
  manifest: ({ browser }) => {
    const isFirefox = browser === 'firefox';
    return {
      name: '__MSG_extName__',
      description: '__MSG_extDescription__',
      default_locale: 'en',
      icons: {
        16: 'icons/icon-16.png',
        32: 'icons/icon-32.png',
        48: 'icons/icon-48.png',
        128: 'icons/icon-128.png',
      },
      action: {
        default_icon: {
          16: 'icons/icon-16.png',
          32: 'icons/icon-32.png',
          48: 'icons/icon-48.png',
        },
        default_title: 'BoltDL',
      },
      permissions: [
        'downloads',
        'cookies',
        'contextMenus',
        'storage',
        'webRequest',
        'notifications',
        'activeTab',
        'scripting',
      ],
      host_permissions: ['http://*/*', 'https://*/*'],
      ...(isFirefox
        ? {
            browser_specific_settings: {
              gecko: {
                id: 'boltdl-extension@huhichao.github.io',
                strict_min_version: '115.0',
                data_collection_permissions: {
                  required: ['none'],
                },
              },
            },
          }
        : {}),
    };
  },
});
