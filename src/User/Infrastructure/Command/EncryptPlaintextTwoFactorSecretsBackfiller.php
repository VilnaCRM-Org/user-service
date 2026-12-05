<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Command;

use App\User\Domain\Contract\TwoFactorSecretEncryptorInterface;
use App\User\Domain\Entity\User;
use ArrayAccess;
use Doctrine\ODM\MongoDB\DocumentManager;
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
 * Idempotent: an encrypted value never reads as plain text, and each write is conditional
 * on the value that was read, so a concurrent change or a second run touches nothing.
 *
 * @psalm-type DocumentValue = object|string|int|float|bool|null
 * @psalm-type DocumentMap = array<string, DocumentValue>|ArrayAccess<string, DocumentValue>
 * @psalm-type Document = DocumentMap|object|null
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
        $plainText = 0;
        $encrypted = 0;
        $unrecognized = [];

        foreach ($this->secretDocuments() as $document) {
            $secret = $this->value($document, 'twoFactorSecret');
            $kind = $this->classify($secret);

            if ($kind === self::UNRECOGNIZED) {
                $unrecognized[] = $this->userId($document);
            }

            if ($kind === self::PLAIN_TEXT) {
                ++$plainText;
                $encrypted += $dryRun ? 0 : $this->encryptInPlace($document, (string) $secret);
            }
        }

        return [
            'plainText' => $plainText,
            'encrypted' => $encrypted,
            'unrecognized' => $unrecognized,
            'dryRun' => $dryRun,
        ];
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

    private function classify(mixed $secret): string
    {
        return is_string($secret) ? $this->classifyString($secret) : self::SKIPPED;
    }

    private function classifyString(string $secret): string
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

    /** @param Document $document */
    private function encryptInPlace(mixed $document, string $secret): int
    {
        return $this->usersCollection()->updateOne(
            ['_id' => $this->value($document, '_id'), 'twoFactorSecret' => $secret],
            ['$set' => ['twoFactorSecret' => $this->encryptor->encrypt($secret)]]
        )->getModifiedCount();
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
