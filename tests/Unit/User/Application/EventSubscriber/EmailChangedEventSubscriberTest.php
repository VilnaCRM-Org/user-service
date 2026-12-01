<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\EventSubscriber;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\EventSubscriber\EmailChangedEventSubscriber;
use App\User\Application\Factory\EmailFactoryInterface;
use App\User\Domain\Event\EmailChangedEvent;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Component\Mime\Email;
use Symfony\Contracts\Translation\TranslatorInterface;

final class EmailChangedEventSubscriberTest extends UnitTestCase
{
    public function testTheOldAddressIsToldTheAccountMoved(): void
    {
        $event = new EmailChangedEvent('uid', 'new@example.com', 'old@example.com', 'eid');
        $email = new Email();
        $translator = $this->createMock(TranslatorInterface::class);
        $translator->method('trans')->willReturnCallback(
            static fn (string $id, array $params = []): string => $id . json_encode($params)
        );
        $emailFactory = $this->createMock(EmailFactoryInterface::class);
        $emailFactory->expects($this->once())
            ->method('create')
            ->with(
                'old@example.com',
                'email_change.completed.subject[]',
                'email_change.completed.text{"newEmail":"new@example.com"}',
                'email/confirm.html.twig'
            )
            ->willReturn($email);
        $mailer = $this->createMock(MailerInterface::class);
        $mailer->expects($this->once())->method('send')->with($email);

        (new EmailChangedEventSubscriber($mailer, $emailFactory, $translator))->__invoke($event);
    }

    public function testSubscribedTo(): void
    {
        $subscriber = new EmailChangedEventSubscriber(
            $this->createMock(MailerInterface::class),
            $this->createMock(EmailFactoryInterface::class),
            $this->createMock(TranslatorInterface::class)
        );

        $this->assertSame([EmailChangedEvent::class], $subscriber->subscribedTo());
    }
}
