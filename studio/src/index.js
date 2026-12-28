/**
 * @typedef {{ projectId: string, revision: number }} ReleaseMetadata
 */

/**
 * Formats metadata for the release preview header.
 * @param {ReleaseMetadata} metadata
 * @returns {string}
 */
export function releaseLabel(metadata) {
  if (!metadata.projectId.trim()) {
    throw new Error("projectId must not be empty");
  }
  if (!Number.isInteger(metadata.revision) || metadata.revision < 0) {
    throw new Error("revision must be a non-negative integer");
  }
  return `${metadata.projectId}@r${metadata.revision}`;
}
