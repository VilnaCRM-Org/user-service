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

    public function testChangeAvatarStoresKeyAndUrlAndReturnsNoPreviousKey(): void
    {
        $previous = $this->user->changeAvatar('first.webp', 'https://cdn.test/first.webp');

        $this->assertNull($previous);
        $this->assertSame('first.webp', $this->user->getAvatarKey());
        $this->assertSame('https://cdn.test/first.webp', $this->user->getAvatarUrl());
    }

    public function testChangeAvatarReturnsThePreviousKey(): void
    {
        $this->user->changeAvatar('first.webp', 'https://cdn.test/first.webp');

        $previous = $this->user->changeAvatar('second.webp', 'https://cdn.test/second.webp');

        $this->assertSame('first.webp', $previous);
        $this->assertSame('second.webp', $this->user->getAvatarKey());
        $this->assertSame('https://cdn.test/second.webp', $this->user->getAvatarUrl());
    }

    public function testRemoveAvatarClearsKeyAndUrlAndReturnsPreviousKey(): void
    {
        $this->user->changeAvatar('first.webp', 'https://cdn.test/first.webp');

        $previous = $this->user->removeAvatar();

        $this->assertSame('first.webp', $previous);
        $this->assertNull($this->user->getAvatarKey());
        $this->assertNull($this->user->getAvatarUrl());
    }

    public function testRemoveAvatarWithoutAvatarReturnsNull(): void
    {
        $this->assertNull($this->user->removeAvatar());
    }

    public function testExposeAvatarUrlDoesNotChangeTheKey(): void
    {
        $this->user->changeAvatar('first.webp', 'https://old.test/first.webp');

        $this->user->exposeAvatarUrl('https://new.test/first.webp');

        $this->assertSame('first.webp', $this->user->getAvatarKey());
        $this->assertSame('https://new.test/first.webp', $this->user->getAvatarUrl());

        $this->user->exposeAvatarUrl(null);
        $this->assertNull($this->user->getAvatarUrl());
    }
}
