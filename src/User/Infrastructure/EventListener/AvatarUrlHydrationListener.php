<?php

declare(strict_types=1);

namespace App\User\Infrastructure\EventListener;

use App\User\Domain\Contract\AvatarUrlResolverInterface;
use App\User\Domain\Entity\UserInterface;
use Doctrine\ODM\MongoDB\Event\LifecycleEventArgs;

/**
 * The avatar URL depends on deployment configuration, so it is derived from the persisted
 * key whenever a user is loaded instead of being stored in the database.
 */
final readonly class AvatarUrlHydrationListener
{
    public function __construct(private AvatarUrlResolverInterface $urlResolver)
    {
    }

    public function postLoad(LifecycleEventArgs $event): void
    {
        $user = $event->getDocument();
        if (!$user instanceof UserInterface) {
            return;
        }

        $key = $user->getAvatarKey();
        $user->exposeAvatarUrl($key === null ? null : $this->urlResolver->resolve($key));
    }
}
