<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Entity;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\EmailChangeRequest;
use DateTimeImmutable;

final class EmailChangeRequestTest extends UnitTestCase
{
    public function testExposesItsState(): void
    {
        $createdAt = new DateTimeImmutable('2026-01-01 10:00:00');
        $expiresAt = new DateTimeImmutable('2026-01-02 10:00:00');
        $request = new EmailChangeRequest(
            'confirm-hash',
            'cancel-hash',
            'user-id',
            'old@example.com',
            'new@example.com',
            $expiresAt,
            $createdAt
        );

        $this->assertSame('confirm-hash', $request->getConfirmationTokenHash());
        $this->assertSame('cancel-hash', $request->getCancellationTokenHash());
        $this->assertSame('user-id', $request->getUserID());
        $this->assertSame('old@example.com', $request->getOldEmail());
        $this->assertSame('new@example.com', $request->getNewEmail());
        $this->assertSame($expiresAt, $request->getExpiresAt());
        $this->assertSame($createdAt, $request->getCreatedAt());
    }

    public function testIsExpiredOnlyAfterTheExpiryInstant(): void
    {
        $expiresAt = new DateTimeImmutable('2026-01-02 10:00:00');
        $request = new EmailChangeRequest(
            'c',
            'x',
            'u',
            'o@e.co',
            'n@e.co',
            $expiresAt,
            $expiresAt
        );

        $this->assertFalse($request->isExpired($expiresAt));
        $this->assertFalse($request->isExpired($expiresAt->modify('-1 second')));
        $this->assertTrue($request->isExpired($expiresAt->modify('+1 second')));
    }
}
