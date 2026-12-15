// @ts-check
// Read old queue names only while moving a phase project.
'use strict';

/**
 * Both tokens admit hyphens, so a filename tells us membership without revealing the trigger.
 * @param {unknown} name one directory-entry name
 * @returns {boolean}
 */
export const isQueueName = (name) => typeof name === 'string'
  && name.startsWith('DEFERRED-') && name.endsWith('.json')
  && name.length > 'DEFERRED-.json'.length;
