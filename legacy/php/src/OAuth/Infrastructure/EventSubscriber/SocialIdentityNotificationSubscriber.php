<?php

declare(strict_types=1);

namespace App\OAuth\Infrastructure\EventSubscriber;

use App\Shared\Domain\Bus\Event\DomainEventSubscriberInterface;
use App\User\Application\Factory\EmailFactoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Contracts\Translation\TranslatorInterface;

/**
 * Sends the account owner the translated notice for a social identity change.
 */
abstract readonly class SocialIdentityNotificationSubscriber implements
    DomainEventSubscriberInterface
{
    public function __construct(
        private MailerInterface $mailer,
        private EmailFactoryInterface $emailFactory,
        private TranslatorInterface $translator,
        private UserRepositoryInterface $userRepository,
    ) {
    }

    /**
     * @param string $translationPrefix key prefix; ".subject" and ".text" are appended
     */
    protected function notifyOwner(
        string $userId,
        string $provider,
        string $translationPrefix
    ): void {
        $user = $this->userRepository->findById($userId);
        if ($user === null) {
            return;
        }

        $this->mailer->send($this->emailFactory->create(
            $user->getEmail(),
            $this->translator->trans($translationPrefix . '.subject'),
            $this->translator->trans(
                $translationPrefix . '.text',
                ['provider' => $provider]
            ),
            'email/confirm.html.twig'
        ));
    }
}
