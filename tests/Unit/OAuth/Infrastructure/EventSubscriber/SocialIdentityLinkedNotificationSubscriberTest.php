<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\EventSubscriber;

use App\OAuth\Domain\Event\SocialIdentityLinkedEvent;
use App\OAuth\Infrastructure\EventSubscriber\SocialIdentityLinkedNotificationSubscriber;
use App\OAuth\Infrastructure\EventSubscriber\SocialIdentityNotificationSubscriber;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Factory\EmailFactory;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Contracts\Translation\TranslatorInterface;

final class SocialIdentityLinkedNotificationSubscriberTest extends
    SocialIdentityNotificationSubscriberTestCase
{
    #[\Override]
    protected function createSubscriber(
        MailerInterface $mailer,
        EmailFactory $emailFactory,
        TranslatorInterface $translator,
        UserRepositoryInterface $users,
    ): SocialIdentityNotificationSubscriber {
        return new SocialIdentityLinkedNotificationSubscriber(
            $mailer,
            $emailFactory,
            $translator,
            $users,
        );
    }

    #[\Override]
    protected function createEvent(string $userId, string $provider): object
    {
        return new SocialIdentityLinkedEvent(
            $userId,
            $provider,
            $this->faker->uuid(),
            $this->faker->uuid(),
        );
    }

    #[\Override]
    protected function eventClass(): string
    {
        return SocialIdentityLinkedEvent::class;
    }

    #[\Override]
    protected function translationPrefix(): string
    {
        return 'email.social_identity.linked';
    }
}
