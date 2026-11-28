<?php

declare(strict_types=1);

namespace App\Shared\Application\DTO;

use App\Shared\Application\Bus\Event\BusEnvelopeTooLargeException;
use InvalidArgumentException;

/**
 * The company event bus envelope read by notification-service.
 *
 * Members: `id` (lowercase UUID, the deduplication key), `type`, `occurredAt`
 * (RFC 3339, UTC), `data`, and the optional `userId` scope member. The rules
 * mirror the producer contract of notification-service, so that a record the
 * consumer would skip silently is refused here instead, including a record
 * value (the whole JSON, see toJson) larger than 64 KiB.
 */
final readonly class BusEnvelope
{
    private const UUID_PATTERN =
        '/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/D';
    private const TYPE_PATTERN = '/^[a-z][a-z0-9]*([._-][a-z0-9]+)*$/D';
    private const TYPE_MAX_LENGTH = 128;
    private const RECORD_MAX_BYTES = 65536;
    private const OCCURRED_AT_PATTERN =
        '/^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])T([01]\d|2[0-3]):[0-5]\d:[0-5]\dZ$/D';

    /**
     * @param array<string, array<string, int|string>|string> $data
     */
    public function __construct(
        private string $id,
        private string $type,
        private string $occurredAt,
        private array $data,
        private ?string $userId = null
    ) {
        $this->assertMatches(self::UUID_PATTERN, $id, 'id');
        $this->assertMatches(self::TYPE_PATTERN, $type, 'type');
        $this->assertMatches(self::OCCURRED_AT_PATTERN, $occurredAt, 'occurredAt');

        if (mb_strlen($type) > self::TYPE_MAX_LENGTH) {
            throw new InvalidArgumentException('Bus envelope type is too long.');
        }

        if ($userId !== null) {
            $this->assertMatches(self::UUID_PATTERN, $userId, 'userId');
        }

        $size = strlen($this->toJson());
        if ($size > self::RECORD_MAX_BYTES) {
            throw new BusEnvelopeTooLargeException($size, self::RECORD_MAX_BYTES);
        }
    }

    public function id(): string
    {
        return $this->id;
    }

    public function type(): string
    {
        return $this->type;
    }

    public function occurredAt(): string
    {
        return $this->occurredAt;
    }

    /**
     * @return array<string, array<string, int|string>|string>
     */
    public function data(): array
    {
        return $this->data;
    }

    public function userId(): ?string
    {
        return $this->userId;
    }

    /**
     * The record key: the owner keeps one user's events ordered per partition.
     */
    public function key(): string
    {
        return $this->userId ?? $this->id;
    }

    public function toJson(): string
    {
        $members = [
            'id' => $this->id,
            'type' => $this->type,
            'occurredAt' => $this->occurredAt,
        ];

        if ($this->userId !== null) {
            $members['userId'] = $this->userId;
        }

        $members['data'] = $this->data;

        return json_encode(
            $members,
            JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE
        );
    }

    private function assertMatches(string $pattern, string $value, string $member): void
    {
        if (preg_match($pattern, $value) !== 1) {
            throw new InvalidArgumentException(
                sprintf('Bus envelope member "%s" is malformed.', $member)
            );
        }
    }
}
