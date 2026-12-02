<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Factory;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Factory\EmailChangeRequestFactory;

final class EmailChangeRequestFactoryTest extends UnitTestCase
{
    public function testStoresOnlyHashesAndExpiresInADay(): void
    {
        $before = new \DateTimeImmutable();

        $request = (new EmailChangeRequestFactory())->create(
            'confirm-token',
            'cancel-token',
            'user-id',
            'old@example.com',
            'new@example.com'
        );

        $this->assertSame(hash('sha256', 'confirm-token'), $request->getConfirmationTokenHash());
        $this->assertSame(hash('sha256', 'cancel-token'), $request->getCancellationTokenHash());
        $this->assertSame('user-id', $request->getUserID());
        $this->assertSame('old@example.com', $request->getOldEmail());
        $this->assertSame('new@example.com', $request->getNewEmail());
        $this->assertGreaterThanOrEqual($before, $request->getCreatedAt());
        $this->assertSame(
            86400,
            $request->getExpiresAt()->getTimestamp() - $request->getCreatedAt()->getTimestamp()
        );
    }
}
