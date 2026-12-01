<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\EventSubscriber;

use App\OAuth\Domain\Event\SocialIdentityUnlinkedEvent;
use App\OAuth\Infrastructure\EventSubscriber\SocialIdentityUnlinkedNotificationSubscriber;
use App\OAuth\Infrastructure\EventSubscriber\SocialIdentityNotificationSubscriber;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Factory\EmailFactory;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Contracts\Translation\TranslatorInterface;

final class SocialIdentityUnlinkedNotificationSubscriberTest extends
    SocialIdentityNotificationSubscriberTestCase
{
    #[\Override]
    protected function createSubscriber(
        MailerInterface $mailer,
        EmailFactory $emailFactory,
        TranslatorInterface $translator,
        UserRepositoryInterface $users,
    ): SocialIdentityNotificationSubscriber {
        return new SocialIdentityUnlinkedNotificationSubscriber(
            $mailer,
            $emailFactory,
            $translator,
            $users,
        );
    }

    #[\Override]
    protected function createEvent(string $userId, string $provider): object
    {
        return new SocialIdentityUnlinkedEvent(
            $userId,
            $provider,
            'session-id',
            $this->faker->uuid(),
        );
    }

    #[\Override]
    protected function eventClass(): string
    {
        return SocialIdentityUnlinkedEvent::class;
    }

    #[\Override]
    protected function translationPrefix(): string
    {
        return 'email.social_identity.unlinked';
    }
}
