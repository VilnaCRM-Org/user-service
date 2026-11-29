<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Command;

use App\OAuth\Domain\Entity\SocialIdentity;
use App\User\Domain\Entity\User;
use ArrayAccess;
use Doctrine\ODM\MongoDB\DocumentManager;
use Generator;
use MongoDB\BSON\UTCDateTime;
use MongoDB\Collection;

/**
 * Marks accounts that were created by a social sign-in as having no known
 * password. Such accounts pre-date the `hasPassword` field and read as `true`.
 *
 * `hasPassword` is nullable: a document stored before the field existed hydrates
 * as null and is never written back as true, so a missing or null value means the
 * account is still unbackfilled.
 *
 * An account is treated as social-created when its `hasPassword` is missing or
 * null and its earliest social identity was linked within MAX_CREATION_GAP_MS
 * of the moment encoded in its UUID v7 id (the social sign-in creates both in
 * one request). Accounts that were auto-linked to a social identity later, and
 * accounts with a non-v7 id, are never touched.
 *
 * @psalm-type BackfillResult = array{matched: int, modified: int, dryRun: bool}
 * @psalm-type DocumentValue = object|string|int|float|bool|null
 * @psalm-type DocumentMap = array<string, DocumentValue>|ArrayAccess<string, DocumentValue>
 * @psalm-type Document = DocumentMap|object|null
 */
final class BackfillSocialAccountsHasPasswordBackfiller
{
    private const BATCH_SIZE = 100;
    private const MAX_CREATION_GAP_MS = 300_000;
    private const UUID_V7_PATTERN = '/^[0-9a-f]{12}7[0-9a-f]{3}[89ab][0-9a-f]{15}$/';

    public function __construct(private readonly DocumentManager $documentManager)
    {
    }

    /** @return BackfillResult */
    public function backfill(bool $dryRun): array
    {
        $matched = 0;
        $modified = 0;

        foreach ($this->identityBatches() as $batch) {
            $ids = $this->socialCreatedUserIds($batch);
            $matched += count($ids);

            if (!$dryRun && $ids !== []) {
                $modified += $this->markPasswordUnknown($ids);
            }
        }

        return ['matched' => $matched, 'modified' => $modified, 'dryRun' => $dryRun];
    }

    /**
     * Streams the identities sorted by user id, so one user's identities are
     * adjacent and a batch is only closed when the next user starts.
     *
     * @return Generator<int, array<string, int>> user id => earliest identity creation, in ms
     */
    private function identityBatches(): Generator
    {
        $batch = [];

        foreach ($this->identityDocuments() as $document) {
            $identity = $this->identityCreation($document);

            if ($identity === null) {
                continue;
            }

            [$userId, $millis] = $identity;

            if (!isset($batch[$userId]) && count($batch) === self::BATCH_SIZE) {
                yield $batch;
                $batch = [];
            }

            $batch[$userId] = min($batch[$userId] ?? $millis, $millis);
        }

        if ($batch !== []) {
            yield $batch;
        }
    }

    /** @return iterable<array-key, Document> */
    private function identityDocuments(): iterable
    {
        return $this->identitiesCollection()->find([], [
            'projection' => ['_id' => 0, 'user_id' => 1, 'created_at' => 1],
            'sort' => ['user_id' => 1],
            'batchSize' => self::BATCH_SIZE,
        ]);
    }

    /**
     * @param Document $document
     *
     * @return array{string, int}|null user id and identity creation, in ms
     */
    private function identityCreation(mixed $document): ?array
    {
        $userId = $this->value($document, 'user_id');
        $createdAt = $this->value($document, 'created_at');

        if (!is_string($userId) || !$createdAt instanceof UTCDateTime) {
            return null;
        }

        return [$userId, (int) (string) $createdAt];
    }

    /**
     * @param array<string, int> $identities
     *
     * @return list<string>
     */
    private function socialCreatedUserIds(array $identities): array
    {
        $ids = [];
        $cursor = $this->usersCollection()->find(
            ['_id' => ['$in' => array_keys($identities)], 'hasPassword' => null],
            ['projection' => ['_id' => 1]]
        );

        foreach ($cursor as $document) {
            $id = $this->value($document, '_id');

            if (is_string($id) && $this->isCreatedWithIdentity($id, $identities[$id] ?? null)) {
                $ids[] = $id;
            }
        }

        return $ids;
    }

    private function isCreatedWithIdentity(string $userId, ?int $identityMillis): bool
    {
        $hex = strtolower(str_replace('-', '', $userId));

        if ($identityMillis === null || preg_match(self::UUID_V7_PATTERN, $hex) !== 1) {
            return false;
        }

        $createdMillis = hexdec(substr($hex, 0, 12));

        return abs($identityMillis - $createdMillis) <= self::MAX_CREATION_GAP_MS;
    }

    /** @param list<string> $ids */
    private function markPasswordUnknown(array $ids): int
    {
        return $this->usersCollection()->updateMany(
            ['_id' => ['$in' => $ids], 'hasPassword' => null],
            ['$set' => ['hasPassword' => false]]
        )->getModifiedCount();
    }

    /** @param Document $document */
    private function value(mixed $document, string $field): mixed
    {
        if (is_array($document)) {
            return $document[$field] ?? null;
        }

        if ($document instanceof ArrayAccess) {
            return $document->offsetExists($field) ? $document->offsetGet($field) : null;
        }

        return null;
    }

    private function usersCollection(): Collection
    {
        return $this->documentManager->getDocumentCollection(User::class);
    }

    private function identitiesCollection(): Collection
    {
        return $this->documentManager->getDocumentCollection(SocialIdentity::class);
    }
}
