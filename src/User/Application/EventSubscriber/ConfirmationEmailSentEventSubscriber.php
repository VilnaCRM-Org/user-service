<?php

declare(strict_types=1);

namespace App\User\Application\EventSubscriber;

use App\Shared\Application\Factory\FrontendUrlFactory;
use App\Shared\Domain\Bus\Event\DomainEventSubscriberInterface;
use App\User\Application\Factory\EmailFactoryInterface;
use App\User\Domain\Event\ConfirmationEmailSentEvent;
use App\User\Domain\Repository\TokenRepositoryInterface;
use Psr\Log\LoggerInterface;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Contracts\Translation\TranslatorInterface;

final readonly class ConfirmationEmailSentEventSubscriber implements
    DomainEventSubscriberInterface
{
    public function __construct(
        private MailerInterface $mailer,
        private TokenRepositoryInterface $tokenRepository,
        private LoggerInterface $logger,
        private TranslatorInterface $translator,
        private EmailFactoryInterface $emailFactory,
        private FrontendUrlFactory $frontendUrlFactory
    ) {
    }

    public function __invoke(ConfirmationEmailSentEvent $event): void
    {
        $tokenValue = $event->tokenValue;
        $emailAddress = $event->emailAddress;

        $token = $this->tokenRepository->find($tokenValue);

        if ($token !== null) {
            $this->tokenRepository->save($token);
        }

        $confirmationUrl = $this->frontendUrlFactory->create(
            '/confirm-email',
            ['token' => $tokenValue]
        );

        $email = $this->emailFactory->create(
            $emailAddress,
            $this->translator->trans('email.confirm.subject'),
            $this->translator->trans(
                'email.confirm.text',
                ['confirmationUrl' => $confirmationUrl]
            ),
            'email/email_confirmation.html.twig',
            [
                'token' => $tokenValue,
                'confirmationUrl' => $confirmationUrl,
            ]
        );

        $this->mailer->send($email);

        $this->logger->info('Confirmation token send to ' . $emailAddress);
    }

    /**
     * @return array<string>
     *
     * @psalm-return list{ConfirmationEmailSentEvent::class}
     */
    #[\Override]
    public function subscribedTo(): array
    {
        return [ConfirmationEmailSentEvent::class];
    }
}
