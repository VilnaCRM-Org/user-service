<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Command;

use App\User\Domain\Contract\TwoFactorSecretEncryptorInterface;
use App\User\Domain\Entity\User;
use ArrayAccess;
use Doctrine\ODM\MongoDB\DocumentManager;
use Generator;
use MongoDB\Collection;

/**
 * One-off migration: encrypts the TOTP secrets that were stored as plain text before
 * encryption was introduced, so `TwoFactorCodeValidator` can refuse anything that does not
 * decrypt.
 *
 * A stored value is classified, in this order, as
 *  - encrypted: it decrypts with the configured key, so it is left alone;
 *  - plain text: it is a base32 TOTP secret (the alphabet `TOTPFactory` generates, at least
 *    16 characters), so it is encrypted;
 *  - unrecognized: neither. It is reported and never modified, because it cannot be told
 *    apart from a ciphertext under another key.
 *
 * A first, read-only pass classifies every value. If any is unrecognized (for example because
 * the key is wrong) nothing is written. Otherwise a second pass encrypts the plain-text ones
 * in bulk batches of BATCH_SIZE, never on a dry run.
 *
 * Idempotent: an encrypted value never reads as plain text, and each write is conditional
 * on the value that was read, so a concurrent change or a second run touches nothing.
 *
 * @psalm-type DocumentValue = object|string|int|float|bool|null
 * @psalm-type DocumentMap = array<string, DocumentValue>|ArrayAccess<string, DocumentValue>
 * @psalm-type Document = DocumentMap|object|null
 * @psalm-type UpdateOperation = array{
 *     updateOne: array{array<string, DocumentValue>, array<string, array<string, string>>}
 * }
 * @psalm-type MigrationResult = array{
 *     plainText: int,
 *     encrypted: int,
 *     unrecognized: list<string>,
 *     dryRun: bool
 * }
 */
final class EncryptPlaintextTwoFactorSecretsBackfiller
{
    private const BATCH_SIZE = 100;
    private const TOTP_SECRET_PATTERN = '/^[A-Z2-7]{16,}={0,6}$/';
    private const SKIPPED = 'skipped';
    private const PLAIN_TEXT = 'plain-text';
    private const UNRECOGNIZED = 'unrecognized';

    public function __construct(
        private readonly DocumentManager $documentManager,
        private readonly TwoFactorSecretEncryptorInterface $encryptor,
    ) {
    }

    /** @return MigrationResult */
    public function backfill(bool $dryRun): array
    {
        $scan = $this->scan();

        return [
            'plainText' => $scan['plainText'],
            'encrypted' => $this->shouldWrite($dryRun, $scan)
                ? $this->encryptAll()
                : 0,
            'unrecognized' => $scan['unrecognized'],
            'dryRun' => $dryRun,
        ];
    }

    /**
     * Read-only pass over every stored secret: nothing is written until all of them are known
     * to be either encrypted or plain text, so a wrong key cannot leave a half-migrated state.
     * Only the plain-text count and the unrecognized ids are kept, so memory does not grow with
     * the number of plain-text secrets (the unrecognized ids are the failure report).
     *
     * @return array{plainText: int, unrecognized: list<string>}
     */
    private function scan(): array
    {
        $plainText = 0;
        $unrecognized = [];

        foreach ($this->secretDocuments() as $document) {
            $kind = $this->classify($this->secret($document));

            if ($kind === self::UNRECOGNIZED) {
                $unrecognized[] = $this->userId($document);
            }

            $plainText += $kind === self::PLAIN_TEXT ? 1 : 0;
        }

        return ['plainText' => $plainText, 'unrecognized' => $unrecognized];
    }

    /**
     * A second pass is needed only when there is something to encrypt and nothing unrecognized.
     *
     * @param array{plainText: int, unrecognized: list<string>} $scan
     */
    private function shouldWrite(bool $dryRun, array $scan): bool
    {
        return !$dryRun && $scan['plainText'] > 0 && $scan['unrecognized'] === [];
    }

    /** Second pass: writes one bulk batch of conditional updates at a time. */
    private function encryptAll(): int
    {
        $modified = 0;

        foreach ($this->plainTextBatches() as $operations) {
            $modified += $this->usersCollection()
                ->bulkWrite($operations, ['ordered' => false])
                ->getModifiedCount();
        }

        return $modified;
    }

    /** @return Generator<int, list<UpdateOperation>> */
    private function plainTextBatches(): Generator
    {
        $batch = [];

        foreach ($this->plainTextUpdates() as $update) {
            $batch[] = $update;

            if (count($batch) === self::BATCH_SIZE) {
                yield $batch;
                $batch = [];
            }
        }

        if ($batch !== []) {
            yield $batch;
        }
    }

    /** @return Generator<int, UpdateOperation> */
    private function plainTextUpdates(): Generator
    {
        foreach ($this->secretDocuments() as $document) {
            $secret = $this->secret($document);

            if ($this->classify($secret) === self::PLAIN_TEXT) {
                yield $this->conditionalUpdate($this->value($document, '_id'), $secret);
            }
        }
    }

    /**
     * @param DocumentValue $id
     *
     * @return UpdateOperation
     */
    private function conditionalUpdate(mixed $id, string $secret): array
    {
        $filter = ['_id' => $id, 'twoFactorSecret' => $secret];
        $update = ['$set' => ['twoFactorSecret' => $this->encryptor->encrypt($secret)]];

        return ['updateOne' => [$filter, $update]];
    }

    /** @return iterable<array-key, Document> */
    private function secretDocuments(): iterable
    {
        return $this->usersCollection()->find(
            ['twoFactorSecret' => ['$type' => 'string']],
            [
                'projection' => ['_id' => 1, 'twoFactorSecret' => 1],
                'sort' => ['_id' => 1],
                'batchSize' => self::BATCH_SIZE,
            ]
        );
    }

    private function classify(string $secret): string
    {
        if ($this->isEncrypted($secret)) {
            return self::SKIPPED;
        }

        return preg_match(self::TOTP_SECRET_PATTERN, $secret) === 1
            ? self::PLAIN_TEXT
            : self::UNRECOGNIZED;
    }

    private function isEncrypted(string $secret): bool
    {
        try {
            $this->encryptor->decrypt($secret);

            return true;
        } catch (\Exception) {
            return false;
        }
    }

    /**
     * A missing or non-string value reads as '' so it is reported as unrecognized.
     *
     * @param Document $document
     */
    private function secret(mixed $document): string
    {
        $secret = $this->value($document, 'twoFactorSecret');

        return is_string($secret) ? $secret : '';
    }

    /** @param Document $document */
    private function userId(mixed $document): string
    {
        $id = $this->value($document, '_id');

        return is_string($id) ? $id : 'unknown';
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
}
