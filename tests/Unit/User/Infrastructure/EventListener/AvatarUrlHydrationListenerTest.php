<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\EventListener;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Contract\AvatarUrlResolverInterface;
use App\User\Domain\Entity\UserInterface;
use App\User\Infrastructure\EventListener\AvatarUrlHydrationListener;
use Doctrine\ODM\MongoDB\DocumentManager;
use Doctrine\ODM\MongoDB\Event\LifecycleEventArgs;

final class AvatarUrlHydrationListenerTest extends UnitTestCase
{
    public function testExposesTheResolvedUrlForAUserWithAnAvatar(): void
    {
        $resolver = $this->createMock(AvatarUrlResolverInterface::class);
        $resolver->expects($this->once())->method('resolve')->with('k.webp')
            ->willReturn('https://cdn.test/k.webp');
        $user = $this->createMock(UserInterface::class);
        $user->method('getAvatarKey')->willReturn('k.webp');
        $user->expects($this->once())->method('exposeAvatarUrl')->with('https://cdn.test/k.webp');

        (new AvatarUrlHydrationListener($resolver))->postLoad($this->event($user));
    }

    public function testExposesNullForAUserWithoutAnAvatar(): void
    {
        $resolver = $this->createMock(AvatarUrlResolverInterface::class);
        $resolver->expects($this->never())->method('resolve');
        $user = $this->createMock(UserInterface::class);
        $user->method('getAvatarKey')->willReturn(null);
        $user->expects($this->once())->method('exposeAvatarUrl')->with(null);

        (new AvatarUrlHydrationListener($resolver))->postLoad($this->event($user));
    }

    public function testIgnoresOtherDocuments(): void
    {
        $resolver = $this->createMock(AvatarUrlResolverInterface::class);
        $resolver->expects($this->never())->method('resolve');

        (new AvatarUrlHydrationListener($resolver))->postLoad($this->event(new \stdClass()));
    }

    private function event(object $document): LifecycleEventArgs
    {
        return new LifecycleEventArgs(
            $document,
            $this->createMock(DocumentManager::class)
        );
    }
}
