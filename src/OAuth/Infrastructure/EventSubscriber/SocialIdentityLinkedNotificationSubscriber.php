<?php

declare(strict_types=1);

namespace App\OAuth\Infrastructure\EventSubscriber;

use App\OAuth\Domain\Event\SocialIdentityLinkedEvent;
use App\Shared\Domain\Bus\Event\DomainEventSubscriberInterface;
use App\User\Application\Factory\EmailFactoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Contracts\Translation\TranslatorInterface;

/**
 * Tells the account owner that a new sign-in method was linked, so a link made
 * from a hijacked session does not go unnoticed.
 */
final readonly class SocialIdentityLinkedNotificationSubscriber implements
    DomainEventSubscriberInterface
{
    public function __construct(
        private MailerInterface $mailer,
        private EmailFactoryInterface $emailFactory,
        private TranslatorInterface $translator,
        private UserRepositoryInterface $userRepository,
    ) {
    }

    public function __invoke(SocialIdentityLinkedEvent $event): void
    {
        $user = $this->userRepository->findById($event->userId);
        if ($user === null) {
            return;
        }

        $this->mailer->send($this->emailFactory->create(
            $user->getEmail(),
            $this->translator->trans('email.social_identity.linked.subject'),
            $this->translator->trans(
                'email.social_identity.linked.text',
                ['provider' => $event->provider]
            ),
            'email/confirm.html.twig'
        ));
    }

    /**
     * @return array<string>
     *
     * @psalm-return list{SocialIdentityLinkedEvent::class}
     */
    #[\Override]
    public function subscribedTo(): array
    {
        return [SocialIdentityLinkedEvent::class];
    }
}
