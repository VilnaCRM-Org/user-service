<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Entity;

final class UserAvatarTest extends UserTestCase
{
    public function testNewUserHasNoAvatar(): void
    {
        $this->assertNull($this->user->getAvatarKey());
        $this->assertNull($this->user->getAvatarUrl());
    }

    public function testSetAvatarStoresKeyAndUrlAndReturnsNoPreviousKey(): void
    {
        $previous = $this->user->setAvatar('first.webp', 'https://cdn.test/first.webp');

        $this->assertNull($previous);
        $this->assertSame('first.webp', $this->user->getAvatarKey());
        $this->assertSame('https://cdn.test/first.webp', $this->user->getAvatarUrl());
    }

    public function testSetAvatarReturnsThePreviousKey(): void
    {
        $this->user->setAvatar('first.webp', 'https://cdn.test/first.webp');

        $previous = $this->user->setAvatar('second.webp', 'https://cdn.test/second.webp');

        $this->assertSame('first.webp', $previous);
        $this->assertSame('second.webp', $this->user->getAvatarKey());
        $this->assertSame('https://cdn.test/second.webp', $this->user->getAvatarUrl());
    }

    public function testClearingTheAvatarClearsKeyAndUrlAndReturnsPreviousKey(): void
    {
        $this->user->setAvatar('first.webp', 'https://cdn.test/first.webp');

        $previous = $this->user->setAvatar(null, null);

        $this->assertSame('first.webp', $previous);
        $this->assertNull($this->user->getAvatarKey());
        $this->assertNull($this->user->getAvatarUrl());
    }

    public function testClearingTheAvatarWithoutAvatarReturnsNull(): void
    {
        $this->assertNull($this->user->setAvatar(null, null));
    }

    public function testSetAvatarUrlDoesNotChangeTheKey(): void
    {
        $this->user->setAvatar('first.webp', 'https://old.test/first.webp');

        $this->user->setAvatarUrl('https://new.test/first.webp');

        $this->assertSame('first.webp', $this->user->getAvatarKey());
        $this->assertSame('https://new.test/first.webp', $this->user->getAvatarUrl());

        $this->user->setAvatarUrl(null);
        $this->assertNull($this->user->getAvatarUrl());
    }
}
